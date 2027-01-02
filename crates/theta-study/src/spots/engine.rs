//! The one place the postflop sessions talk to the postflop engine.
//!
//! Everything goes through theta-upi's PioSOLVER-style command interpreter (`Session`), the
//! same code the `theta-upi` binary runs, as UPI text: `set_range`, `build_tree`, `go`,
//! `show_strategy`, `calc_ev`, ... The replies are Pio's documented formats (rows of 1326
//! numbers in Pio's hand order, `EV OOP: x` lines). Speaking the command language keeps this
//! adapter independent of theta-postflop's internals, which change while its solver is tuned;
//! a reply format is the only contract.

use std::panic::{catch_unwind, AssertUnwindSafe};
use theta_pio::{Outcome, Session};

/// A decision's nodelock as stored: the strategy per hand and action, and which hands are nodelocked.
pub type NodeLock = (Vec<Vec<f64>>, Vec<bool>);

pub(crate) const NUM_COMBOS: usize = 1326;

/// One engine session: one tree at a time, as in Pio.
pub(crate) struct Engine {
    session: Session,
    /// A command panicked: the session may be half way through a change; refuse further use.
    broken: Option<String>,
    /// The rayon pool of a solve's iterations and checks (`fast_iterate`, `fast_results`) and its thread count, kept
    /// from one chunk of iterations to the next until `release_pool` (the end of the solve call). A new pool per
    /// chunk and per check (before 2026-12-18) started 11 fresh threads each time, whose scratch pools and
    /// allocator heaps warmed up again while the old ones wound down: a GTO Wizard turn created 155 threads in 60
    /// iterations (results/arena_storage_2026-12-18).
    pool: std::sync::Mutex<Option<(usize, std::sync::Arc<rayon::ThreadPool>)>>,
    /// The estimate counts the tree without the dead-card river merge (a feature that unmerges after the build: the
    /// bunching effect).
    unmerged_estimate: bool,
    /// A spot of Theta's kernel holds a lock set by a command of Pio's (`look_for_raw_locks`).
    raw_lock: bool,
}

/// Why a spot's nodelocks cannot be edited (`Engine::may_edit_locks`).
const RAW_LOCK: &str = "this spot has a lock set by a PioSolver command (lock_node, lock_line, lock_up_to, combo_lock_node): remove it with unlock_node or unlock_all of the upi operation, or solve again, and use Theta's nodelock (postflop_lock)";

/// What `calc_results` reports: the game value of each player (chips of the pot they win on
/// average), each one's best-response value (MES) and the exploitability in chips.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Results {
    pub ev: [f64; 2],
    pub mes: [f64; 2],
    pub exploitability: f64,
    /// The two gains whose average `exploitability` is (OOP, IP).
    pub gain: [f64; 2],
}

impl Results {
    /// What a target is held against by `rule`; NaN where a number it needs is none. (Not below 0: rounding can put a gain there.)
    pub fn held(&self, rule: Rule) -> f64 {
        match rule {
            Rule::Average => self.exploitability,
            Rule::Worst => self.gain.into_iter().fold(0.0, theta_runtime::gains::max64),
        }
    }
}

/// `show_node`: what kind of node a path names.
#[derive(Clone, Debug)]
pub(crate) enum NodeKind {
    /// A decision of player 0 (OOP) or 1 (IP).
    Decision { player: usize, board: String, pot: f64, invested: [f64; 2] },
    Chance { board: String },
    End { what: String },
}

/// A row of values per action, one for each hand, and the hands' weights.
type ValuesOfHands = (Vec<Vec<f64>>, Vec<f64>);

impl Engine {
    pub fn new() -> Self {
        Engine {
            session: Session::new(),
            broken: None,
            pool: std::sync::Mutex::new(None),
            unmerged_estimate: false,
            raw_lock: false,
        }
    }

    /// Runs one UPI line and returns its reply. A reply line that starts with `ERROR` is an
    /// error. A panic inside the interpreter (a command whose Pio behaviour is not ported) is
    /// an error too, and the session is not used again.
    pub fn cmd(&mut self, line: &str) -> Result<String, String> {
        let reply = self.raw(line)?;
        if let Some(e) = reply.lines().find(|l| l.starts_with("ERROR")) {
            return Err(e.trim_start_matches("ERROR:").trim().to_string());
        }
        Ok(reply)
    }

    /// [`Engine::cmd`] for `dump_tree` and `load_tree`, which .cfr files are parked behind (`spots::cfr_parked`).
    pub fn cfr(&mut self, line: &str) -> Result<String, String> {
        match self.run(line, true)? {
            r if r.starts_with("ERROR") => Err(r.lines().next().unwrap_or("").trim_start_matches("ERROR:").trim().to_string()),
            r => Ok(r),
        }
    }

    /// One UPI line, reply as it is (errors included); `None` for `exit`.
    pub fn raw(&mut self, line: &str) -> Result<String, String> {
        self.run(line, false)
    }

    fn run(&mut self, line: &str, cfr: bool) -> Result<String, String> {
        if let Some(why) = &self.broken {
            return Err(format!("this postflop session stopped working after an internal error ({why}); start a new one"));
        }
        let session = &mut self.session;
        match catch_unwind(AssertUnwindSafe(|| if cfr { session.execute_cfr(line) } else { session.execute(line) })) {
            Ok(Outcome::Reply(text)) => Ok(text),
            Ok(Outcome::Silent) | Ok(Outcome::Exit) => Ok(String::new()),
            Err(panic) => {
                let detail = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_else(|| "no message".into());
                let first = line.split_whitespace().next().unwrap_or("").to_string();
                self.broken = Some(format!("{first}: {detail}"));
                let shown = if theta_runtime::environment::DEBUG.on() { format!(" [{detail}]") } else { String::new() };
                Err(format!(
                    "\"{first}\" is not supported in this state (PioSOLVER itself crashes here); start a new spot.{shown}"
                ))
            }
        }
    }

    /// A reply of rows of numbers (`nan` included), one row per line.
    pub fn rows(&mut self, line: &str) -> Result<Vec<Vec<f64>>, String> {
        let reply = self.cmd(line)?;
        Ok(reply
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.split_whitespace().map(|t| t.parse::<f64>().unwrap_or(f64::NAN)).collect())
            .collect())
    }

    /// The 1326 hand names in Pio's order (`show_hand_order`).
    pub fn hand_order(&mut self) -> Result<Vec<String>, String> {
        let names: Vec<String> = self.cmd("show_hand_order")?.split_whitespace().map(String::from).collect();
        if names.len() != NUM_COMBOS {
            return Err(format!("show_hand_order gave {} hands", names.len()));
        }
        Ok(names)
    }

    pub fn results(&mut self) -> Result<Results, String> {
        let text = self.cmd("calc_results")?;
        let mut r = Results::default();
        for line in text.lines() {
            let Some((key, value)) = line.rsplit_once(':') else { continue };
            let Ok(v) = value.trim().parse::<f64>() else { continue };
            match key.trim() {
                "EV OOP" => r.ev[0] = v,
                "EV IP" => r.ev[1] = v,
                "OOP's MES" => r.mes[0] = v,
                "IP's MES" => r.mes[1] = v,
                "Exploitable for" => r.exploitability = v,
                _ => {}
            }
        }
        r.gain = [r.mes[0] - r.ev[0], r.mes[1] - r.ev[1]];
        Ok(r)
    }

    /// Runs `steps` more iterations and waits for them.
    pub fn iterate(&mut self, steps: u64) -> Result<(), String> {
        self.cmd(&format!("go {steps} steps"))?;
        self.cmd("wait_for_solver")?;
        Ok(())
    }

    pub fn iterations(&mut self) -> Result<u64, String> {
        self.cmd("show_iters")?.trim().parse::<u64>().map_err(|e| format!("show_iters: {e}"))
    }

    pub fn children(&mut self, path: &str) -> Result<Vec<String>, String> {
        let text = self.cmd(&format!("show_children {path}"))?;
        Ok(text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.trim().rsplit(':').next().unwrap_or("").to_string())
            .collect())
    }

    /// The node at `path`. The root prints Pio's multi-line form; others one line
    /// (`IP_DEC <board> pot P invested a b`, `CHANCE <board> n cards`, `END_NODE ...`).
    pub fn node(&mut self, path: &str, root_pot: f64, root_board: &str) -> Result<NodeKind, String> {
        let text = self.cmd(&format!("show_node {path}"))?;
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let body = lines.get(1).copied().unwrap_or("");
        let words: Vec<&str> = body.split_whitespace().collect();
        let player = match words.first().copied() {
            Some("OOP_DEC") => 0,
            Some("IP_DEC") => 1,
            Some("CHANCE") => return Ok(NodeKind::Chance { board: words.get(1).unwrap_or(&"").to_string() }),
            Some(_) => return Ok(NodeKind::End { what: body.to_string() }),
            None => return Err(format!("show_node {path}: no reply")),
        };
        if words.len() >= 6 && words[2] == "pot" {
            let n = |i: usize| words[i].parse::<f64>().map_err(|e| format!("show_node {path}: {e}"));
            return Ok(NodeKind::Decision {
                player,
                board: words[1].to_string(),
                pot: n(3)?,
                invested: [n(5)?, n(6)?],
            });
        }
        // The root: nothing invested yet.
        Ok(NodeKind::Decision { player, board: root_board.to_string(), pot: root_pot, invested: [0.0, 0.0] })
    }
}

// ------------------------------------------------------------ the engine itself (fast kernel)
//
// What UPI has no command for goes to theta-postflop's `Game` directly, through theta-upi's
// `Session::with_game`: the fast DCFR kernel (`Game::iterate`), its exploitability, terminal
// payoffs (ICM, bounties), strategy locks, live bet caps and the estimate before building.

use theta_pio::theta_postflop::solver::{Gains, Rule};
use theta_pio::theta_postflop::{self as tp, Game};

pub(crate) use tp::estimate::Estimate;
pub(crate) use tp::payoff::{OutcomeValues, Terminal, TerminalKind};
pub(crate) use tp::tree::StreetCaps;

impl Engine {
    /// The built game, for code beside the engine (play as model, `postflop::model`).
    pub fn with_game<R>(&self, f: impl FnOnce(&mut Game) -> R) -> Result<R, String> {
        self.game(f)
    }

    /// [`Engine::with_game`] on the solve's threads (`threads` as for a solve): for a walk that is parallel inside, which
    /// would else run on rayon's global pool, all the cores, whatever the spot's threads (a report's two workers).
    pub fn with_game_on<R: Send>(&self, threads: usize, f: impl FnOnce(&mut Game) -> R + Send) -> Result<R, String> {
        let pool = self.solve_pool(threads)?;
        self.game(|g| pool.install(theta_runtime::control::carry(theta_runtime::files::carry(|| f(g)))))
    }

    /// `Game::state_fingerprint`: equal numbers, an untouched game.
    pub fn state(&self) -> Result<u64, String> {
        self.game(|g| g.state_fingerprint())
    }

    /// Everything attached to `from`'s game, set on this one too (`Game::attach_from`).
    pub fn attach_from(&self, from: &Engine) -> Result<(), String> {
        from.may_edit_locks()?;
        from.game(|f| self.game(|g| g.attach_from(f)))??.map_err(String::from)
    }

    pub(super) fn game<R>(&self, f: impl FnOnce(&mut Game) -> R) -> Result<R, String> {
        self.session.with_game(f).ok_or_else(|| "no postflop tree is built (or the solver is running)".to_string())
    }

    /// `game` for a reader or a lock of the node at `path`: the compact storage's shared river subtrees on the way
    /// (theta-postflop `rivers`) are built first (`Game::unshare_along`: that river deal only).
    fn game_at<R>(&self, path: &str, f: impl FnOnce(&mut Game) -> R) -> Result<R, String> {
        self.game(|g| g.unshare_along(path).map(|()| f(g)))?.map_err(String::from)
    }

    /// Writes the built game as theta's native postflop save (`.theta`, theta_postflop::save)
    /// with `settings` (JSON text) to rebuild it from; `strategy16` keeps only the average strategies.
    pub fn save_native(&self, path: &str, settings: &str, strategy16: bool) -> Result<(), String> {
        let options = tp::save::Options {
            precision: if strategy16 { tp::save::Precision::Strategy16 } else { tp::save::Precision::F32 },
            ..Default::default()
        };
        theta_runtime::files::save_with(
            std::path::Path::new(path),
            |e| format!("{path}: {e}"),
            |out| self.game(|g| tp::save::save(g, settings, out, options))?.map_err(String::from),
        )
    }

    /// Puts a native save's numbers into the built game (built from the file's settings).
    pub fn load_native(&self, path: &str) -> Result<(), String> {
        let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(path, &e).text(format!("{path}: {e}")))?);
        self.game(|g| tp::save::install(g, &mut file).map(|_| ()))?.map_err(String::from)
    }

    /// The hands a loaded file holds, for Pio's algorithms (`theta_pio`'s `Session::take_frozen_hands`).
    pub fn take_frozen_hands(&mut self) {
        self.session.take_frozen_hands();
    }

    /// Pio's algorithms: every dealt card its own (`theta_pio`'s `Session::tell_twin_cards_apart`).
    pub fn tell_twin_cards_apart(&mut self) {
        self.session.tell_twin_cards_apart();
    }

    /// Takes away the lock a command of Pio's set at `path`, on a spot of Theta's kernel; the averages begin again.
    pub fn unlock_raw(&mut self, path: &str) -> Result<(), String> {
        self.cmd(&format!("unlock_node {path}"))?;
        self.game(|g| if g.iteration > 0 { g.restart_averaging(10) })?;
        self.look_for_raw_locks()
    }

    /// Whether the decision at `path` is locked by a command of Pio's, wholly or in part.
    pub fn has_pios_lock(&self, path: &str) -> Result<bool, String> {
        self.game_at(path, |g| match g.walk_path(path)?.node {
            tp::tree::Node::Action(a) => Ok(a.locked || a.frozen().is_some()),
            _ => Ok(false),
        })?
    }

    /// Asked before every edit of nodelocks and of what is attached like them (postflop_lock and its undo, incentives, a player
    /// model, a trusted read, a private copy to edit), and by the functions here that make one: a spot of Theta's kernel has
    /// Theta's nodelocks or locks of Pio's commands, never both. Neither knows the other's, and each edit lost or changed one
    /// of them without a word (until 2026-12-26). `postflop_lock` on a spot of Pio's algorithms sets its locks by those
    /// commands itself: not asked there.
    pub fn may_edit_locks(&self) -> Result<(), String> {
        if self.raw_lock { Err(RAW_LOCK.into()) } else { Ok(()) }
    }

    /// Looks for locks of Pio's commands: after such a command, and in a file just opened. They hold what is shown
    /// (`locks::play_the_average`).
    pub fn look_for_raw_locks(&mut self) -> Result<(), String> {
        self.raw_lock = self.game(tp::locks::play_the_average)?;
        Ok(())
    }

    /// One UPI line on a spot of Theta's kernel. A command that locks, or writes strategies over what a nodelock holds (Pio's
    /// own solve too: its walks do not know Theta's nodelocks), is refused beside Theta's nodelocks; `combo_lock_node` also
    /// where rounded rows could not hold some hands. One that
    /// unlocks says that Theta's stay.
    pub fn raw_on_thetas(&mut self, line: &str) -> Result<String, String> {
        let mut words = line.split_whitespace();
        let command = words.next().unwrap_or("");
        // (A script's lines would go past this question.)
        const THEIRS: [&str; 12] = ["load_script", "load_script_silent", "lock_node", "lock_line", "lock_up_to", "combo_lock_node", "set_strategy", "set_equal_strats", "set_mes", "go", "go_cfr", "solve_partial"];
        if THEIRS.contains(&command) && self.game(|g| tp::locks::has_nodelocks(g) || g.trust().is_some())? {
            return Err(format!("{command}: this spot has Theta's nodelocks, a player model or a trusted read: remove them (postflop_lock with unlock_all, postflop_play_as_model with off, postflop_trust without a level), or use postflop_lock, and postflop_resolve to solve on"));
        }
        if command == "combo_lock_node" {
            let storage = self.game(|g| g.storage())?;
            if storage.rounds() {
                return Err(format!("storage {} cannot hold some hands of a decision with combo_lock_node: solve the spot again with storage \"f32\", or lock the whole decision with lock_node", storage.name()));
            }
        }
        let reply = self.raw(line);
        // (After any command beside a lock: set_strategy changes what the locked hands play.)
        if self.raw_lock || ["lock", "tree", "load", "script"].iter().any(|w| command.contains(w)) {
            // (No tree: no lock.)
            self.raw_lock = false;
            let _ = self.look_for_raw_locks();
        }
        if command.starts_with("unlock_") && self.game(|g| tp::locks::has_nodelocks(g)).unwrap_or(false) {
            return reply.map(|r| format!("{}\nTheta's nodelocks stay: remove them with postflop_lock (unlock, unlock_all), a player model with postflop_play_as_model (off)\n", r.trim_end()));
        }
        reply
    }

    /// [`Self::load_native`] of the strategies alone.
    pub fn load_strategies(&self, path: &str) -> Result<(), String> {
        let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(path, &e).text(format!("{path}: {e}")))?);
        self.game(|g| tp::save::install_strategies(g, &mut file).map(|_| ()))?.map_err(String::from)
    }

    /// Refuses the configured spot when no two hands of its ranges can be dealt on its board, with the `folded` players'
    /// hands out of the deck (theta-postflop `deals`): by the cards alone, before anything is built.
    pub fn check_deals(&mut self, folded: &[Vec<u64>]) -> Result<(), String> {
        let board = self.session.tree_config_mut().board.clone();
        self.check_deals_on(&board, folded)
    }

    /// The same on another board.
    pub fn check_deals_on(&self, board: &[tp::cards::Card], folded: &[Vec<u64>]) -> Result<(), String> {
        let r = self.session.ranges();
        tp::deals::check_cards(&["OOP", "IP"], &[&r[0].0, &r[1].0], board, folded).map_err(String::from)
    }

    /// The same with the tables the folded players' cards were counted into.
    pub fn check_deals_weighed(&mut self, bunching: &tp::bunching::Bunching) -> Result<(), String> {
        let board = self.session.tree_config_mut().board.clone();
        let r = self.session.ranges();
        tp::deals::check(&["OOP", "IP"], &[&r[0].0, &r[1].0], &board, Some(bunching)).map_err(String::from)
    }

    /// Memory and time of the tree the current settings would build, without building it.
    pub fn estimate(&mut self, threads: usize, target_pct: f64) -> Result<Estimate, String> {
        let cfg = self.session.tree_config_mut().clone();
        // The bunching effect unmerges the dead-card rivers after the build: count the unmerged tree then.
        let dead = self.session.dead_rivers_on() && !self.unmerged_estimate;
        tp::estimate::estimate_with(
            &cfg,
            self.session.ranges(),
            theta_preflop::resources::resolve_threads_for(
                theta_preflop::tuning::Workload::Postflop,
                threads,
            ),
            target_pct,
            dead,
        ).map_err(String::from)
    }

    /// The smallest chip amount bets are rounded to for the next `build_tree` (1: whole chips,
    /// as Pio; 0.01 keeps sizes of small pots exact).
    pub fn set_chip_unit(&mut self, unit: f64) {
        self.session.tree_config_mut().chip_unit = unit;
    }

    /// The settings and the ranges (OOP, IP) the next `build_tree` takes.
    pub fn tree_inputs(&mut self) -> (tp::tree::TreeConfig, [tp::range::Range; 2]) {
        let ranges = self.session.ranges().map(Clone::clone);
        (self.session.tree_config_mut().clone(), ranges)
    }

    pub fn set_tree_inputs(&mut self, cfg: tp::tree::TreeConfig, ranges: [tp::range::Range; 2]) {
        self.session.set_tree_inputs(cfg, ranges);
    }

    /// `TreeConfig::pio_rounding` for the next `build_tree`: Pio's algorithms.
    pub fn set_pio_rounding(&mut self, on: bool) {
        self.session.tree_config_mut().pio_rounding = on;
    }

    /// The effective stack for the next `build_tree`, exactly (UPI's `set_eff_stack` reads whole chips).
    pub fn set_eff_stack_exact(&mut self, stack: f64) {
        self.session.tree_config_mut().eff_stack = stack;
    }

    /// GTO Wizard's all-in threshold per street (`TreeConfig::allin_commit`) for the next `build_tree`.
    pub fn set_allin_commit(&mut self, share: [f64; 3]) {
        self.session.tree_config_mut().allin_commit = share;
    }

    /// Bet menus that vary by runout and line (`TreeConfig::runout`) for the next `build_tree`.
    pub fn set_runout(&mut self, r: theta_postflop::tree::RunoutSizes) {
        self.session.tree_config_mut().runout = r;
    }

    /// Every player's bet sizes ([player][street]) for the next `build_tree`.
    pub fn set_sizes(&mut self, sizes: [[theta_postflop::tree::StreetSizes; 3]; 2]) {
        self.session.tree_config_mut().sizes = sizes;
    }

    /// The menus set so far ([player][street]: `bets`).
    pub fn sizes(&mut self) -> [[theta_postflop::tree::StreetSizes; 3]; 2] {
        self.session.tree_config_mut().sizes.clone()
    }

    /// Live bet caps for the next `build_tree`.
    pub fn set_caps(&mut self, caps: StreetCaps) {
        self.session.tree_config_mut().caps = caps;
    }

    /// The solve's rayon pool for `threads` (0: theta's thread setting): the kept one when it has that many
    /// threads, else a new one, kept until [`Engine::release_pool`].
    fn solve_pool(&self, threads: usize) -> Result<std::sync::Arc<rayon::ThreadPool>, String> {
        let threads = theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::Postflop, threads);
        let mut kept = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((n, pool)) = kept.as_ref() {
            if *n == threads {
                return Ok(pool.clone());
            }
        }
        let pool = std::sync::Arc::new(rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?);
        *kept = Some((threads, pool.clone()));
        Ok(pool)
    }

    /// Let the solve's threads go (the end of a solve call): an open session between calls keeps no threads, and
    /// their scratch with them.
    pub fn release_pool(&self) {
        *self.pool.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Whether a solve's threads are still kept ([`Engine::release_pool`]).
    #[cfg(test)]
    pub fn holds_threads(&self) -> bool {
        self.pool.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// `n` iterations of theta's fast DCFR kernel on `threads` threads (0: theta's thread setting,
    /// [`theta_preflop::resources::threads`]).
    pub fn fast_iterate(&self, n: u64, threads: usize) -> Result<(), String> {
        let pool = self.solve_pool(threads)?;
        apply_split();
        self.game(|g| {
            pool.install(|| {
                for _ in 0..n {
                    g.iterate();
                }
                // Low-memory mode: the regrets stand in for the strategy sums of every reader
                // until the next iteration (no-op otherwise).
                g.park_last_iterate();
            })
        })
    }

    /// Game values, best-response values and exploitability on the fast walk (chips, or the
    /// payoff's units), and each player's own gap. An error where they cannot be of one strategy (`worst_gain::one_strategy`).
    pub fn fast_results(&self, threads: usize) -> Result<(Results, [f64; 2]), String> {
        let pool = self.solve_pool(threads)?;
        apply_split();
        let (now, trust, depth) = self.game(|g| pool.install(|| (g.gains(Rule::Average, true), g.trust_readout(), 1.0 + 2.0 * g.cfg.eff_stack / g.cfg.pot)))?;
        let of = |now: &Gains| Results { ev: [now.ev[0], now.ev[1]], mes: [now.best[0], now.best[1]], exploitability: now.average, gain: [now.gain[0], now.gain[1]] };
        // "Trust the read" (postflop/exploit.rs): convergence is the trust game's gap.
        if let Some(t) = trust {
            let mut gaps = [t.gap_hero; 2];
            gaps[1 - t.hero] = t.gap_read;
            return Ok((of(&t.gains(now)), gaps));
        }
        let r = of(&now);
        crate::worst_gain::one_strategy(r.ev, r.mes, r.gain, depth)?;
        Ok((r, r.gain))
    }

    /// Storage compact_avg: strategy sums on the compact tree just built (`Game::enable_compact_sums`).
    pub fn enable_compact_sums(&self) -> Result<(), String> {
        self.game(|g| g.enable_compact_sums())?.map_err(String::from)
    }

    /// The CFR variant the game runs.
    pub fn cfr_variant(&self) -> Result<tp::kernel::CfrVariant, String> {
        self.game(|g| g.kernel_options().variant)
    }

    /// The exponent of the averaging weight the strategy sums were built with (`Game::averaging`).
    pub fn averaging(&self) -> Result<u8, String> {
        self.game(|g| g.averaging())
    }

    /// The fast kernel's CFR variant and pruning (theta-postflop `kernel`) for the built game.
    pub fn set_kernel_options(&self, o: tp::kernel::KernelOptions) -> Result<(), String> {
        self.game(|g| g.set_kernel_options(o))
    }

    /// The bunching weights (theta-postflop's `bunching`) on the built game (fast kernel).
    pub fn set_bunching(&self, b: &tp::bunching::Bunching) -> Result<(), String> {
        self.game(|g| g.set_bunching(b))?.map_err(String::from)
    }

    /// The weights a loaded save was solved with (`Game::restore_bunching`: its averages stay).
    pub fn restore_bunching(&self, b: &tp::bunching::Bunching) -> Result<(), String> {
        self.game(|g| g.restore_bunching(b))?.map_err(String::from)
    }

    /// Locks the decision at `path` for the fast kernel: `rows` are the action-major strategy
    /// rows in Pio's 1326-hand order (`show_strategy`), `mask` the hands to lock (all if None).
    pub fn fast_lock(&self, path: &str, rows: &[Vec<f64>], mask: Option<&[bool]>) -> Result<(), String> {
        self.may_edit_locks()?;
        self.game_at(path, |g| {
            // Any card on an isomorphic build; `lock_strategy` keeps the reduced tree when the
            // lock is suit-symmetric and builds the full tree otherwise.
            let (player, avg) = g.strategy_at(path)?;
            let hands = g.t.hands[player].clone();
            let n = hands.len();
            let n_act = avg.len() / n.max(1);
            if rows.len() != n_act {
                return Err(format!("{} strategy rows for {n_act} actions", rows.len()));
            }
            let mut st = vec![0f32; n_act * n];
            let mut m = vec![false; n];
            for (h, &(c1, c2)) in hands.iter().enumerate() {
                let i = tp::cards::combo_index(c1, c2);
                for k in 0..n_act {
                    st[k * n + h] = rows[k][i].max(0.0) as f32;
                }
                m[h] = mask.is_none_or(|mask| mask[i]);
                if m[h] && (0..n_act).map(|k| st[k * n + h]).sum::<f32>() <= 0.0 {
                    // A hand the rows leave empty plays the first action.
                    st[h] = 1.0;
                }
            }
            g.lock_strategy(path, &st, Some(&m)).map_err(String::from)
        })?
    }

    /// Each hand's EV at `path` for `player`, in the payoff's units (chips, or $ under ICM and
    /// bounties), and its weight (reach x matchups), both in Pio's 1326-hand order; NaN / 0 for
    /// hands not in the range.
    pub fn node_evs(&self, path: &str, player: usize) -> Result<(Vec<f64>, Vec<f64>), String> {
        self.game_at(path, |g| {
            let (ev, w) = g.node_hand_evs(path, player)?;
            let mut out = (vec![f64::NAN; NUM_COMBOS], vec![0.0; NUM_COMBOS]);
            for (h, &(c1, c2)) in g.t.hands[player].iter().enumerate() {
                let i = tp::cards::combo_index(c1, c2);
                out.0[i] = ev[h];
                out.1[i] = w[h];
            }
            Ok(out)
        })?
    }

    pub fn fast_unlock(&self, path: &str) -> Result<bool, String> {
        self.may_edit_locks()?;
        self.game_at(path, |g| g.unlock_strategy(path))?.map_err(String::from)
    }

    pub fn iteration(&self) -> Result<u64, String> {
        self.game(|g| g.iteration as u64)
    }

    /// Whether the built game solves without strategy sums, so its answer is the last iterate (`low_memory`, the
    /// compact storage, a last-iterate-only variant): the spike guard's default (theta-postflop `convergence`).
    pub fn last_iterate(&self) -> bool {
        self.game(|g| g.is_last_iterate() || g.is_compact() || g.kernel_options().variant.last_iterate_only()).unwrap_or(false)
    }
}

// ------------------------------------------------------------ node readers on the Game itself
//
// For a spot solved with the fast kernel the node queries read theta-postflop's `Game`
// directly (`walk_path` and the readers on it) instead of UPI's text commands: they work on the
// suit-isomorphic tree as it is (a card the build left out is read through its twin, hands'
// suits swapped), so the spot keeps its smaller memory while it is queried. The numbers are
// those UPI prints (same walks), without the text round trip.

impl Engine {
    /// `build_tree` builds the suit-isomorphic tree (for the fast kernel).
    pub fn set_isomorphic_build(&mut self, on: bool) {
        self.session.set_isomorphic_build(on);
    }

    /// The next `estimate` counts the tree as the bunching effect leaves it (dead-card rivers unmerged).
    pub fn set_unmerged_estimate(&mut self, on: bool) {
        self.unmerged_estimate = on;
    }

    /// An isomorphic `build_tree` merges dead-card rivers or not (`Session::set_dead_rivers`; `None`: on
    /// unless `THETA_DEAD_RIVERS=0`).
    pub fn set_dead_rivers(&mut self, on: Option<bool>) {
        self.session.set_dead_rivers(on);
    }

    /// Whether the next isomorphic `build_tree` merges dead-card rivers.
    #[cfg(test)]
    pub fn builds_dead_rivers(&self) -> bool {
        self.session.dead_rivers_on()
    }

    /// `build_tree` leaves out the Pio v4 walks' payload (the fast kernel never reads it).
    pub fn set_defer_v4_payload(&mut self, on: bool) {
        self.session.set_defer_v4_payload(on);
    }

    /// Whether the built tree is still the reduced isomorphic one.
    pub fn is_isomorphic(&self) -> Result<bool, String> {
        self.game(|g| g.is_isomorphic())
    }

    /// `show_children`'s tokens (cards of a deal in card order, all of them).
    pub fn game_children(&self, path: &str) -> Result<Vec<String>, String> {
        self.game_at(path, |g| g.children_at(path))?.map_err(String::from)
    }

    /// `show_node` from the Game.
    pub fn game_node(&self, path: &str, root_pot: f64, root_board: &str) -> Result<NodeKind, String> {
        let text = self.game_at(path, |g| g.describe_at(path))??;
        let words: Vec<&str> = text.split_whitespace().collect();
        let player = match words.first().copied() {
            Some("OOP_DEC") => 0,
            Some("IP_DEC") => 1,
            Some("CHANCE") => return Ok(NodeKind::Chance { board: words.get(1).unwrap_or(&"").to_string() }),
            Some(_) => return Ok(NodeKind::End { what: text.clone() }),
            None => return Err(format!("{path}: no node")),
        };
        if tp::tree::path_tokens(path)?.is_empty() {
            return Ok(NodeKind::Decision { player, board: root_board.to_string(), pot: root_pot, invested: [0.0, 0.0] });
        }
        let n = |i: usize| words.get(i).and_then(|w| w.parse::<f64>().ok()).ok_or_else(|| format!("{path}: {text}"));
        Ok(NodeKind::Decision { player, board: words[1].to_string(), pot: n(3)?, invested: [n(5)?, n(6)?] })
    }

    /// `show_strategy`: one row of 1326 per action (0 for hands not in the range or on the board).
    pub fn game_strategy(&self, path: &str) -> Result<Vec<Vec<f64>>, String> {
        self.game_at(path, |g| {
            let (player, avg) = g.strategy_at(path)?;
            let board = g.walk_path(path)?.board;
            let hands = &g.t.hands[player];
            let n = hands.len();
            let n_act = avg.len() / n.max(1);
            let mut rows = vec![vec![0.0f64; NUM_COMBOS]; n_act];
            for (h, &(c1, c2)) in hands.iter().enumerate() {
                if board.contains(&c1) || board.contains(&c2) {
                    continue;
                }
                let i = tp::cards::combo_index(c1, c2);
                for (k, row) in rows.iter_mut().enumerate() {
                    row[i] = avg[k * n + h] as f64;
                }
            }
            Ok(rows)
        })?
    }

    /// Both players' reaches at `path` in Pio's 1326 order (board hands 0), and the board.
    fn planes(g: &Game, path: &str) -> Result<([Vec<f32>; 2], Vec<tp::cards::Card>), String> {
        let v = g.walk_path(path)?;
        let mut planes = [vec![0.0f32; NUM_COMBOS], vec![0.0f32; NUM_COMBOS]];
        for p in 0..2 {
            for (h, &(c1, c2)) in g.t.hands[p].iter().enumerate() {
                if !v.board.contains(&c1) && !v.board.contains(&c2) {
                    planes[p][tp::cards::combo_index(c1, c2)] = v.reach[p][h];
                }
            }
        }
        Ok((planes, v.board))
    }

    /// `show_range <player> <path>`.
    pub fn game_range(&self, player: usize, path: &str) -> Result<Vec<f64>, String> {
        self.game_at(path, |g| Self::planes(g, path).map(|(p, _)| p[player].iter().map(|&x| x as f64).collect()))?
    }

    /// `calc_ev <player> <path>`: chip EV per hand and its matchup weight (1326 each).
    pub fn game_ev(&self, player: usize, path: &str) -> Result<Vec<Vec<f64>>, String> {
        self.game_at(path, |g| {
            // With bunching the solver's own walk, the one that knows the weights (Pio's knows none).
            let (ev, w, reach) = if g.bunching().is_some() {
                let (ev, w) = g.node_chip_evs(path, player)?;
                (ev, w, g.walk_path(path)?.reach)
            } else {
                g.node_ev_weight_at(path, player)?
            };
            let mut rows = vec![vec![f64::NAN; NUM_COMBOS], vec![0.0; NUM_COMBOS]];
            for (h, &(c1, c2)) in g.t.hands[player].iter().enumerate() {
                let i = tp::cards::combo_index(c1, c2);
                let r = reach[player][h];
                rows[0][i] = if r == 0.0 || r.is_nan() { ev[h] * f64::INFINITY } else { ev[h] };
                rows[1][i] = w[h];
            }
            Ok(rows)
        })?
    }

    /// The `lock_strategy` nodelock at `path` as `fast_lock` takes it back: action-major rows in Pio's 1326-hand
    /// order and the nodelocked hands (Pio's `show_locked_combos`); `None` when the decision has none. Below a card an
    /// isomorphic build left out, the twin's lock read through the suit swap, so a restore gives the same lock.
    pub fn lock_at(&self, path: &str) -> Result<Option<NodeLock>, String> {
        self.game_at(path, |g| {
            let v = g.walk_path(path)?;
            let tp::tree::Node::Action(a) = v.node else {
                return Err(format!("{path} is not a decision"));
            };
            let Some(l) = a.strategy_lock() else { return Ok(None) };
            let p = a.player;
            let hands = &g.t.hands[p];
            let n = hands.len();
            let n_act = a.actions.len();
            let mut rows = vec![vec![0.0f64; NUM_COMBOS]; n_act];
            let mut mask = vec![false; NUM_COMBOS];
            for (h, &(c1, c2)) in hands.iter().enumerate() {
                if v.board.contains(&c1) || v.board.contains(&c2) {
                    continue;
                }
                let t = v.perm.as_ref().map_or(h, |q| q[p][h] as usize);
                let i = tp::cards::combo_index(c1, c2);
                mask[i] = l.mask[t];
                for (k, row) in rows.iter_mut().enumerate() {
                    row[i] = l.strategy[k * n + t] as f64;
                }
            }
            Ok(Some((rows, mask)))
        })?
    }

    /// Whether some decision has a lock of Pio's on part of the range (`combo_lock_node`).
    pub fn holds_hands(&self) -> Result<bool, String> {
        use tp::tree::Node;
        fn held(n: &Node) -> bool {
            match n {
                Node::Action(a) => a.frozen().is_some() || a.children.iter().any(held),
                // (Shared river subtrees hold no locks.)
                Node::Chance(c) => c.built_children().iter().any(held),
                _ => false,
            }
        }
        self.game(|g| held(&g.root))
    }

    /// Pio's own lock at `path` where it is on part of the range (`combo_lock_node`): its hands, 1326 order. None: a whole decision (`lock_node`), or no lock.
    pub fn pio_lock_at(&self, path: &str) -> Result<Option<Vec<usize>>, String> {
        self.game_at(path, |g| {
            let tp::tree::Node::Action(a) = g.walk_path(path)?.node else {
                return Err(format!("{path} is not a decision"));
            };
            let hands = &g.t.hands[a.player];
            Ok(a.frozen().filter(|_| !a.locked).map(|f| f.iter().zip(hands).filter(|x| *x.0).map(|(_, &(c, d))| tp::cards::combo_index(c, d)).collect()))
        })?
    }

    /// The hands (1326 order) of `player`'s range that the cards on the way to `path` leave.
    pub fn dealt_hands(&self, path: &str, player: usize) -> Result<Vec<usize>, String> {
        self.game_at(path, |g| {
            let v = g.walk_path(path)?;
            Ok(g.t.hands[player].iter().filter(|h| !v.board.contains(&h.0) && !v.board.contains(&h.1)).map(|&(a, b)| tp::cards::combo_index(a, b)).collect())
        })?
    }

    /// The per-action incentives at `path` (Pio's `show_incentives`), or none.
    pub fn incentives_at(&self, path: &str) -> Result<Option<Vec<f32>>, String> {
        self.game_at(path, |g| match g.walk_path(path)?.node {
            tp::tree::Node::Action(a) => Ok(a.incentives().filter(|v| v.iter().any(|&x| x != 0.0)).map(<[f32]>::to_vec)),
            _ => Err(format!("{path} is not a decision")),
        })?
    }

    /// Whether some decision is nodelocked in any way (as [`Engine::locked_paths`] lists them): stops at the first.
    pub fn has_nodelocks(&self) -> Result<bool, String> {
        self.game(|g| tp::locks::has_locks(g))
    }

    /// Bytes of one copy of the GPU's list of the nodelocks (theta-postflop `subtree_plan::lock_entry`: a flag per hand and the
    /// strategy rows, 4 bytes each).
    pub fn lock_list_bytes(&self) -> Result<u64, String> {
        self.game(|g| tp::locks::lock_list_bytes(g))
    }

    /// Every decision of the tree as built that is nodelocked in any way: a `lock_strategy` lock (postflop_lock), the
    /// whole-node flag (UPI `lock_node` / `lock_line` / `lock_up_to`) or frozen hands (UPI `combo_lock_node`); paths in
    /// tree order. One walk, a path string only grown and cut back; reads no rows.
    pub fn locked_paths(&self) -> Result<Vec<String>, String> {
        use tp::tree::Node;
        fn walk(n: &Node, path: &mut String, out: &mut Vec<String>) {
            match n {
                Node::Action(a) => {
                    if a.locked || a.strategy_lock().is_some() || a.frozen().is_some() {
                        out.push(path.clone());
                    }
                    for c in &a.children {
                        let len = path.len();
                        path.push(':');
                        path.push_str(&tp::tree::child_id(a.invested, c));
                        walk(c, path, out);
                        path.truncate(len);
                    }
                }
                Node::Chance(c) => {
                    for (ch, &card) in c.built_children().iter().zip(&c.cards) {
                        let len = path.len();
                        path.push(':');
                        path.push_str(&tp::cards::card_str(card));
                        walk(ch, path, out);
                        path.truncate(len);
                    }
                }
                _ => {}
            }
        }
        self.game(|g| {
            let mut out = Vec::new();
            walk(&g.root, &mut "r:0".to_string(), &mut out);
            out
        })
    }

    /// Per-action incentives at `path` (theta-postflop `Game::set_incentives`), or none.
    pub fn set_incentives(&self, path: &str, incentives: Option<Vec<f32>>) -> Result<(), String> {
        self.may_edit_locks()?;
        self.game_at(path, |g| g.set_incentives(path, incentives))?.map_err(String::from)
    }

    /// "Trust the read" on (`hero` 0/1, level `p`) or off (`None`): theta-postflop's RNR.
    pub fn set_trust(&self, trust: Option<(usize, f64)>) -> Result<(), String> {
        self.may_edit_locks()?;
        self.game(|g| match trust {
            Some((hero, p)) => g.set_trust(hero, p),
            None => {
                g.clear_trust();
                Ok(())
            }
        })?.map_err(String::from)
    }

    pub fn trust(&self) -> Result<Option<(usize, f64)>, String> {
        self.game(|g| g.trust())
    }

    pub fn trust_readout(&self, threads: usize) -> Result<Option<tp::solver::TrustReadout>, String> {
        let threads = theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::Postflop, threads);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
        self.game(|g| pool.install(|| g.trust_readout()))
    }

    /// The exploit view at `path` for `player` (who acts there): each action's best-response
    /// value per hand (rows of 1326, NaN where the hand is not in the range or meets no
    /// opponent hand) and the hand's weight (reach x matchups).
    pub fn node_best_response(&self, path: &str, player: usize, threads: usize) -> Result<(Vec<Vec<f64>>, Vec<f64>), String> {
        let read = |g: &Game| g.node_best_response(path, player).map(Some);
        Ok(self.of_all_hands(path, player, threads, read)?.expect("a best response of the solve's own range is always there"))
    }

    /// [`Engine::node_best_response`] against a range filled up where the opponent hardly ever makes the bet faced
    /// (`Game::node_best_response_filled`), his hands of `as_they_are` (1326) left out of it. None: nothing was to be filled.
    pub fn node_best_response_filled(&self, path: &str, player: usize, at_least: f32, as_they_are: &[bool], threads: usize) -> Result<Option<ValuesOfHands>, theta_runtime::error::Error> {
        self.of_all_hands(path, player, threads, |g| {
            let left_out: Vec<bool> = g.t.hands[1 - player].iter().map(|&(c1, c2)| as_they_are[tp::cards::combo_index(c1, c2)]).collect();
            g.node_best_response_filled(path, player, at_least, &left_out)
        })
    }

    /// Of every hand (1326) of `player` at `path` the first of its suit twins (`Game::first_suit_twins`).
    pub fn first_suit_twins(&self, path: &str, player: usize) -> Result<Vec<usize>, theta_runtime::error::Error> {
        self.game_at(path, |g| {
            let at = |h: usize| tp::cards::combo_index(g.t.hands[player][h].0, g.t.hands[player][h].1);
            let mut first: Vec<usize> = (0..NUM_COMBOS).collect();
            g.first_suit_twins(path, player)?.iter().enumerate().for_each(|(h, &twin)| first[at(h)] = at(twin as usize));
            Ok(first)
        })?
    }

    /// What `read` says of `player`'s hands at `path` (rows of values, and weights), laid out over the 1326: NaN and 0 for a hand not in the
    /// range. On `threads` of its own, gone when it is read.
    fn of_all_hands<F>(&self, path: &str, player: usize, threads: usize, read: F) -> Result<Option<ValuesOfHands>, theta_runtime::error::Error>
    where
        F: FnOnce(&Game) -> Result<Option<ValuesOfHands>, theta_runtime::error::Error> + Send,
    {
        let threads = theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::Postflop, threads);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
        self.game_at(path, |g| {
            let Some((rows, weights)) = pool.install(|| read(g))? else { return Ok(None) };
            let spread = |row: &[f64], absent: f64| {
                let mut out = vec![absent; NUM_COMBOS];
                g.t.hands[player].iter().zip(row).for_each(|(&(c1, c2), &value)| out[tp::cards::combo_index(c1, c2)] = value);
                out
            };
            Ok(Some((rows.iter().map(|row| spread(row, f64::NAN)).collect(), spread(&weights, 0.0))))
        })?
    }

    /// The WHY split at `path` (`crate::why::split`): `groups` labels the opponent's hands in
    /// Pio's 1326 order. Returns the view (per hand of the acting player, the game's order) and
    /// each of those hands' 1326 index.
    pub fn why(&self, path: &str, base: Option<usize>, target: Option<usize>, groups: &[u16], threads: usize) -> Result<(crate::why::split::WhySplit, Vec<usize>), String> {
        let threads = theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::Postflop, threads);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
        self.game_at(path, |g| {
            pool.install(|| {
                let p = match g.walk_path(path)?.node {
                    tp::Node::Action(a) => a.player,
                    _ => return Err("nobody acts here".to_string()),
                };
                let opp: Vec<u16> = g.t.hands[1 - p].iter().map(|&(a, b)| groups[tp::cards::combo_index(a, b)]).collect();
                let view = crate::why::split::split(g, path, base, target, &opp)?;
                let index = g.t.hands[p].iter().map(|&(a, b)| tp::cards::combo_index(a, b)).collect();
                Ok((view, index))
            })
        })?
    }

    /// `calc_eq_node <player> <path>`: equity per hand and its weight (1326 each); with bunching, by the solve's weights.
    pub fn game_equity(&self, player: usize, path: &str) -> Result<Vec<Vec<f64>>, String> {
        let mask = self.session.ranges()[player].0.clone();
        self.game_at(path, |g| {
            if g.bunching().is_some() {
                let (eq, w) = g.node_equity(path, player)?;
                let mut rows = vec![vec![f64::NAN; NUM_COMBOS], vec![0.0; NUM_COMBOS]];
                for (h, &(c1, c2)) in g.t.hands[player].iter().enumerate() {
                    let i = tp::cards::combo_index(c1, c2);
                    (rows[0][i], rows[1][i]) = (eq[h], w[h]);
                }
                return Ok(rows);
            }
            let (planes, board) = Self::planes(g, path)?;
            let (eq, w) = theta_pio::eq_node_rows(&planes[player], &planes[1 - player], &board, &mask);
            Ok(vec![eq.iter().map(|&x| x as f64).collect(), w.iter().map(|&x| x as f64).collect()])
        })?
    }
}

// ------------------------------------------------------------ the GPU (feature `gpu`, macOS; `gpu-cubecl` elsewhere)
//
// Off macOS `GpuRun` is the same subtree walk written in CubeCL (feature `gpu-cubecl`: CUDA, else Vulkan through
// wgpu; 2026-12-20), with copies of the rows instead of shared arenas and no breadth-first fallback. (The hand-written
// WGSL kernel, `gpu-wgpu`, was retired 2026-12-22: CubeCL does all it did.)
//
// theta-postflop's Metal loop (`gpu_kernel::GpuRun`: the faster kernel that takes the tree, the breadth-first `gpu::GpuSolver`
// or the subtree-major `gpu_subtree::SubtreeSolver` on small rivers and where only it fits, results/gpu_speed_2026-12-20): the same DCFR as
// `Game::iterate` on the GPU, or DCFR+ for the last iterate without strategy sums (low_memory and the compact storage,
// results/gpu_compact_2026-12-18), node locks included (2026-12-21), for trees without 16-bit storage (chip EV or payoff tables, exact bunching
// on the breadth-first kernel); `gpu_iterate` runs n iterations there
// and writes the strategy sums (the last-iterate mode: every 8-bit row's scale) back into the `Game`, so every
// reader (exploitability, nodes, save) sees them; `gpu_finish` puts the regrets back. The GPU's regret,
// strategy-sum and 8-bit buffers wrap the game's own arenas (unified memory, no copy: results/layout_2026-12-15)
// whenever the layout allows, which makes both steps no-ops but for the scales; else they are shared-memory copies
// filled straight from the game's nodes. A last-iterate game is parked after each step, as after the CPU's chunks.

/// The GPU solver of a run (a stand-in without the feature: never constructed).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub(crate) type Gpu = tp::gpu_kernel::GpuRun;
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub(crate) enum Gpu {}

/// Whether this build has a GPU path (Metal on macOS, CubeCL with `gpu-cubecl`).
pub(crate) fn gpu_built() -> bool {
    cfg!(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))
}

#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub(crate) fn gpu_available() -> bool {
    tp::gpu_kernel::GpuRun::available()
}
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub(crate) fn gpu_available() -> bool {
    false
}

/// Why the GPU kernel has no device (`THETA_GPU_KERNEL` naming a kernel this build lacks, no Metal device, no CUDA /
/// Vulkan device for CubeCL).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub(crate) fn gpu_unavailable_reason() -> String {
    tp::gpu_kernel::GpuRun::unavailable_reason().unwrap_or_else(|| "no GPU device".into())
}
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub(crate) fn gpu_unavailable_reason() -> String {
    "no GPU device".into()
}

/// `THETA_GPU_KERNEL` naming a kernel this build lacks, or no kernel at all (None: the choice is fine).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub(crate) fn gpu_family_error() -> Option<String> {
    tp::gpu_kernel::family().err().map(|e| e.to_string())
}
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub(crate) fn gpu_family_error() -> Option<String> {
    None
}

impl Engine {
    /// Puts the built game on the GPU; an error says why it cannot run there: separable bunching, 16-bit
    /// storage with exact bunching or locks, compact storage with sums, a CFR variant other than dcfr or dcfr+ for the last
    /// iterate, pruning, a hand with almost no compatible opponent range, no device; and what the kernel in use lacks.
    /// `room`: what the memory limit leaves beside the built game, bytes (None: no limit); `kernel`: the one the run was counted for.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    pub fn gpu_start(&self, room: Option<u64>, kernel: Option<tp::gpu_need::Kernel>) -> Result<Gpu, String> {
        self.game(|g| {
            g.settle();
            Ok(tp::gpu_kernel::GpuRun::start_within(g, room, kernel)?)
        })?
    }
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    pub fn gpu_start(&self, _room: Option<u64>, _kernel: Option<tp::gpu_need::Kernel>) -> Result<Gpu, String> {
        Err(format!("this theta was built without the GPU ({})", super::device::gpu_build_hint()))
    }

    /// `n` iterations on the GPU, then with `sync` the strategy sums into the game (for the readers and a check; the
    /// last-iterate mode: the regrets the GPU holds copies of and the 8-bit rows' scales). Without it the game keeps
    /// the state of the last sync (a chunk that is not a check, `theta_postflop::check_timing`; `gpu_sync` later).
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    pub fn gpu_iterate(&self, gpu: &mut Gpu, n: u64, sync: bool) -> Result<(), String> {
        // Under the game's lock: the GPU may write the game's own arenas (`GpuSolver::is_shared`),
        // so no reader sees a half-updated state.
        self.game(|g| {
            gpu.iterate(n as u32)?;
            if sync {
                gpu.sync_strategy_sums(g)?;
                // Low-memory mode: the regrets stand in for the strategy sums of every reader until the next
                // iteration, as after `fast_iterate` (no-op otherwise; parking moves rows, so the GPU's buffers
                // still wrap them).
                g.park_last_iterate();
            }
            Ok(())
        })?
    }
    /// The GPU's state into the game for the readers and a check (what `gpu_iterate` does with `sync`).
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    pub fn gpu_sync(&self, gpu: &mut Gpu) -> Result<(), String> {
        self.game(|g| {
            gpu.sync_strategy_sums(g)?;
            g.park_last_iterate();
            Ok(())
        })?
    }
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    pub fn gpu_sync(&self, gpu: &mut Gpu) -> Result<(), String> {
        match *gpu {}
    }
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    pub fn gpu_iterate(&self, gpu: &mut Gpu, _n: u64, _sync: bool) -> Result<(), String> {
        match *gpu {}
    }

    /// The end of a GPU run: the regrets back into the game (it can then iterate on the CPU,
    /// be locked or saved).
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    pub fn gpu_finish(&self, gpu: Gpu) -> Result<(), String> {
        self.game(|g| {
            gpu.finish(g)?;
            g.park_last_iterate();
            Ok(())
        })?
    }
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    pub fn gpu_finish(&self, gpu: Gpu) -> Result<(), String> {
        match gpu {}
    }

    /// The built game as before its first iteration (`Game::restart_solve`): after a GPU step that failed and may have
    /// left the rows half updated.
    pub(super) fn restart_solve(&self) -> Result<(), String> {
        self.game(|g| g.restart_solve())?.map_err(String::from)
    }

    /// Start this freshly built game from the solved game of `old`, the spot it replaces (GTOpen 1.62's edit head
    /// start, theta-postflop `warm::carry`; results/warm_resolve_2026-12-22): Ok(Ok(report)) when carried, Ok(Err(why))
    /// when `warm::edit_refusal` refuses (the game stays cold).
    pub(super) fn head_start_from(&self, old: &Engine) -> Result<Result<tp::warm::WarmReport, String>, String> {
        old.game(|og| {
            self.game(|ng| match tp::warm::edit_refusal(og, ng) {
                Some(why) => Ok(Err(why)),
                None => tp::warm::carry(og, ng, tp::warm::EDIT_CLOCK).map(Ok),
            })
        })??.map_err(String::from)
    }

    /// Which GPU kernel a run uses ("breadth_first" or "subtree") and why, for the answer's `run`.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    pub fn gpu_kernel(gpu: &Gpu) -> (&'static str, Option<String>, &'static str) {
        (gpu.kernel().name(), gpu.note().map(str::to_string), gpu.sums())
    }
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    pub fn gpu_kernel(gpu: &Gpu) -> (&'static str, Option<String>, &'static str) {
        match *gpu {}
    }

}

// ------------------------------------------------------------ CPU and GPU together (device "both")
//
// theta-postflop's `gpu_split::SplitRun`: the subtree kernel's units split between the GPU and the CPU each pass (the
// CPU walks its units with its own kernel over the same rows, unified memory), then the top walk on the GPU. A fixed
// `gpu_share` gives the same bits every run; `None` calibrates it (bisected in iterations 2-8 to where both sides finish together).

/// The CPU+GPU run of a solve (a stand-in without the feature: never constructed).
// The solve loop's `device: "both"` (spots.rs) calls these.
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub(crate) type Both = tp::gpu_split::SplitRun;
#[cfg(not(all(feature = "gpu", target_os = "macos")))]
pub(crate) enum Both {}

impl Engine {
    /// Splits the built game's units between the GPU and `cpu_threads` CPU threads (0: the pool as it is); `gpu_share`
    /// the GPU's fraction of the work in (0, 1), `None` calibrated. An error says why it cannot (no Metal device, a
    /// tree the subtree kernel refuses, one unit, copied rows).
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    pub fn both_start(&self, gpu_share: Option<f32>, cpu_threads: usize) -> Result<Both, String> {
        self.game(|g| {
            g.settle();
            tp::gpu_split::SplitRun::new(g, gpu_share, cpu_threads)
        })?.map_err(String::from)
    }
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    pub fn both_start(&self, _gpu_share: Option<f32>, _cpu_threads: usize) -> Result<Both, String> {
        Err("this theta was built without the GPU (cargo build --features gpu, macOS)".into())
    }

    /// `n` iterations on both, then the state into the game for the readers (as `gpu_iterate`).
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    pub fn both_iterate(&self, b: &mut Both, n: u64) -> Result<(), String> {
        self.game(|g| {
            b.iterate(g, n as u32)?;
            b.sync_strategy_sums(g)?;
            g.park_last_iterate();
            Ok(())
        })?
    }
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    pub fn both_iterate(&self, b: &mut Both, _n: u64) -> Result<(), String> {
        match *b {}
    }

    /// The end of a run on both.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    pub fn both_finish(&self, b: Both) -> Result<(), String> {
        self.game(|g| {
            b.finish(g)?;
            g.park_last_iterate();
            Ok(())
        })?
    }
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    pub fn both_finish(&self, b: Both) -> Result<(), String> {
        match b {}
    }
}

/// Sets the fast kernel's thread split (knob `postflop.split`, theta_preflop::tuning; default 5:
/// flop and turn action nodes split, the same bits either way).
pub(crate) fn apply_split() {
    tp::kernel::set_split_below(theta_preflop::tuning::number("postflop.split", None, 5));
}
