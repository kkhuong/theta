//! theta's preflop blueprint: the heads-up preflop game of a table's structure (stacks, blinds,
//! ante) solved exactly over the 169 hand classes with the matrix solver. All-ins are valued by
//! all-in equity; a pot that sees the flop with chips behind by equity with the realization
//! discount of the player out of position (`PREFLOP_DISCOUNT`, scaled by the stack-to-pot
//! ratio). Solved once per structure and kept on disk (`<cache>/play/preflop-<key>.json`) and
//! in memory.
//!
//! A human size that is not in the blueprint is mapped to the nearest one (log of the raise-to
//! ratio); theta's own raises are scaled back to the table (`translate`).

use theta_runtime::error::Error;
use crate::rules::{Move, Structure, Table};
use crate::session::THETA;
use crate::solve;
use crate::tree::{self, StreetTree};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};
use theta_postflop::settle::{Settle, SettleConfig};
use theta_preflop::hands::{class_of_cards, NUM_CLASSES};
use theta_preflop::play_matrix::{MGame, Matrix};
use theta_runtime::gains::{Reached, Rule};
use theta_runtime::registry::{self, Limits, Registry};

/// The out-of-position player's lost share of its equity when the flop comes (deep stacks).
pub const PREFLOP_DISCOUNT: f64 = 0.10;
/// Bumped when the blueprint's tree or model changes: older files are not used.
const VERSION: u32 = 1;

pub struct Blueprint {
    pub tree: StreetTree,
    pub game: MGame,
    /// The table it was built from (structure, button seat 0).
    pub root: Table,
    /// The mean of the two players' gains, chips.
    pub exploitability: f64,
    /// The larger of the two; None: a blueprint of the mean.
    pub largest_gain: Option<f64>,
    pub iterations: u32,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    structure: Structure,
    iterations: u32,
    exploitability: f64,
    #[serde(default)]
    largest_gain: Option<f64>,
    /// Average strategy of every decision, actions x 169.
    strategies: Vec<Vec<f32>>,
}

fn key(s: &Structure, rule: Rule) -> String {
    use sha2::{Digest, Sha256};
    let mut text = serde_json::to_string(&(VERSION, s, PREFLOP_DISCOUNT)).unwrap();
    // (Files from before the setting are of the mean, and keep their name.)
    if rule != Rule::BEFORE {
        text += rule.name();
    }
    let d = Sha256::digest(text.as_bytes());
    d.iter().take(10).map(|b| format!("{b:02x}")).collect()
}

pub fn dir() -> Option<std::path::PathBuf> {
    if let Some(d) = theta_runtime::environment::PLAY_DIR.get() {
        return Some(d);
    }
    theta_runtime::cache::cache_dir().map(|d| d.join("play"))
}

fn root_table(s: &Structure) -> Table {
    // Cards do not matter for the tree; seat 0 is the button.
    Table::new(s.clone(), 0, [[0, 1], [2, 3]], [4, 5, 6, 7, 8])
}

fn build(s: &Structure) -> (Table, StreetTree, MGame) {
    let root = root_table(s);
    let tree = tree::build(&root, &tree::preflop_menu, &[], &|t: &Table| {
        tree::leaf_discount(t, PREFLOP_DISCOUNT)
    });
    let n = NUM_CLASSES;
    let mut w = vec![0.0f32; n * n];
    let mut e = vec![0.0f32; n * n];
    // The process's mode (theta-play is a service, an edge that turns it into the engine's option).
    let compat = theta_runtime::compat::mode();
    for h in 0..n {
        for v in 0..n {
            let m = theta_preflop::preflop::matchup(h, v, compat);
            w[h * n + v] = m.frequency() as f32;
            e[h * n + v] = m.equity().unwrap_or(0.5) as f32;
        }
    }
    // Seat 1 (big blind) is out of position after the flop.
    let game = MGame::new(
        tree.nodes.clone(),
        Matrix::new(n, n, w, &e),
        [vec![1.0; n], vec![1.0; n]],
        1,
    );
    (root, tree, game)
}

type Blueprints = Registry<String, Arc<Blueprint>>;

/// Blueprints in memory (the resource manager's registry `play.blueprints`): the
/// `THETA_PLAY_BLUEPRINTS` (default 8) used last; one dropped is read again from its file.
fn memory() -> &'static Blueprints {
    static MEMORY: OnceLock<&'static Blueprints> = OnceLock::new();
    MEMORY.get_or_init(|| {
        let n = registry::setting(&theta_runtime::environment::PLAY_BLUEPRINTS, 8).max(1) as usize;
        Registry::new(
            "play.blueprints",
            Limits {
                max_entries: n,
                ..Default::default()
            },
        )
        .global()
    })
}

/// The blueprint of a structure: from memory, from disk, or solved now (about a second); an error where that solve
/// breaks down.
///
/// Each rule has its own: the strategies of one are the start of every range after the flop.
pub fn blueprint(s: &Structure, rule: Rule) -> Result<Arc<Blueprint>, Error> {
    let k = key(s, rule);
    let mem = memory();
    if let Some(b) = mem.get(&k) {
        return Ok(b.clone());
    }
    let (root, tree, mut game) = build(s);
    let file = dir().map(|d| d.join(format!("preflop-{k}.json")));
    let stored: Option<Stored> = file
        .as_ref()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .filter(|st: &Stored| {
            st.version == VERSION && st.structure == *s && st.strategies.len() == tree.nodes.len()
        });
    let (iterations, now) = if let Some(st) = stored {
        for (i, strat) in st.strategies.into_iter().enumerate() {
            if !strat.is_empty() {
                game.set_average(i, &strat);
            }
        }
        (st.iterations, Reached { average: st.exploitability, largest: st.largest_gain })
    } else {
        // Target: 0.05% of the big blind... in chips of a 100-chip big blind, 0.1 chip.
        let target = s.big_blind as f64 * 0.001;
        let ex = solve::run(&mut game, target, rule, 3000, None, 100, &mut Settle::new(SettleConfig::OFF))?;
        let st = Stored {
            version: VERSION,
            structure: s.clone(),
            iterations: game.iteration,
            exploitability: ex.average,
            largest_gain: ex.largest,
            strategies: (0..tree.nodes.len())
                .map(|i| {
                    if tree.nodes[i].player.is_some() {
                        game.average(i)
                    } else {
                        vec![]
                    }
                })
                .collect(),
        };
        if let Some(f) = &file {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = theta_runtime::files::write_whole(f, serde_json::to_vec(&st).unwrap());
        }
        (game.iteration, ex)
    };
    let b = Arc::new(Blueprint {
        tree,
        game,
        root,
        exploitability: now.average,
        largest_gain: now.largest,
        iterations,
    });
    mem.insert(k, b.clone(), 0);
    Ok(b)
}

/// Map the table's preflop line onto the blueprint: per action, the blueprint child taken
/// (`mapped` is true where a size was not in the blueprint). Seats are relative to the button
/// (the blueprint's seat 0 is the button).
///
/// `own`: the blueprint action theta (seat [`THETA`]) took at each of its preflop moves, in order. Its raises are scaled
/// to the table ([`translate`]), so the nearest size can be another action than the one it played (a 3-bet over a big
/// open is nearer to the blueprint's all-in): the action it took decides, and the nearest size only where none is known
/// (a session saved before 2026-12-21) or the scaled raise became an all-in.
pub fn map_line(b: &Blueprint, t: &Table, own: &[Option<usize>]) -> Vec<(usize, bool)> {
    let mut out = vec![];
    let mut own = own.iter();
    let mut i = 0;
    // Table chips to the blueprint's (a tournament's blinds are not the blueprint's).
    let scale = b.root.structure.big_blind as f64 / t.structure.big_blind as f64;
    for act in t.actions_on(0) {
        if b.tree.nodes[i].player.is_none() {
            break;
        }
        let moves = &b.tree.moves[i];
        let took = if act.seat == THETA {
            own.next().copied().flatten()
        } else {
            None
        };
        let raise = matches!(
            act.kind,
            crate::rules::Kind::Bet | crate::rules::Kind::Raise
        ) && !act.allin;
        if let Some(a) = took.filter(|&a| raise && matches!(moves.get(a), Some(Move::RaiseTo(_)))) {
            out.push((a, false));
            i = b.tree.nodes[i].children[a];
            continue;
        }
        let mv = match act.kind {
            crate::rules::Kind::Fold => Move::Fold,
            crate::rules::Kind::Check => Move::Check,
            crate::rules::Kind::Call => Move::Call,
            _ => Move::RaiseTo((act.to as f64 * scale).round() as i64),
        };
        let (a, mapped) = match mv {
            Move::RaiseTo(to) => {
                let mut best = None;
                let mut best_d = f64::INFINITY;
                for (k, m) in moves.iter().enumerate() {
                    if let Move::RaiseTo(x) = m {
                        let d = if act.allin && b.allin_to(*x) {
                            -1.0
                        } else {
                            theta_runtime::jmath::ln((to as f64) / (*x as f64)).abs()
                        };
                        if d < best_d {
                            best_d = d;
                            best = Some(k);
                        }
                    }
                }
                match best {
                    Some(k) => (k, moves[k] != mv),
                    None => (
                        moves.iter().position(|m| *m == Move::Call).unwrap_or(0),
                        true,
                    ),
                }
            }
            mv => match moves.iter().position(|m| *m == mv) {
                Some(k) => (k, false),
                // A check where the blueprint calls (or the other way round): the passive move.
                None => (
                    moves
                        .iter()
                        .position(|m| matches!(m, Move::Call | Move::Check))
                        .unwrap_or(0),
                    true,
                ),
            },
        };
        out.push((a, mapped));
        i = b.tree.nodes[i].children[a];
    }
    out
}

impl Blueprint {
    pub fn allin_to(&self, to: i64) -> bool {
        // The blueprint's tables: equal stacks; all-in is the whole starting stack less any ante.
        to == self.root.structure.stack - self.root_ante(0)
            || to == self.root.structure.stack - self.root_ante(1)
    }

    fn root_ante(&self, seat: usize) -> i64 {
        self.root.start[seat] - self.root.stacks[seat] - self.root.street_bet[seat]
    }

    /// The blueprint seat (0 = button) of a table seat.
    pub fn seat(t: &Table, seat: usize) -> usize {
        if seat == t.button {
            0
        } else {
            1
        }
    }

    /// Each class's probability of each action at the node reached by `path` (actions x 169).
    pub fn strategy(&self, path: &[usize]) -> Vec<f32> {
        self.game.average(self.game.node_at(path))
    }

    /// 1326 weights: the range of a table seat after the preflop line (`path` in the
    /// blueprint), each combo weighted by its class's reach.
    pub fn range(&self, path: &[usize], bp_seat: usize) -> Vec<f32> {
        let r = self.game.reach(path);
        let mut out = vec![0.0f32; 1326];
        for (i, (a, b)) in theta_postflop::cards::all_combos().into_iter().enumerate() {
            out[i] = r[bp_seat][class_of_cards(a, b)];
        }
        out
    }
}

/// theta's blueprint move on the table: the same kind; a raise scaled from the blueprint's
/// raise-to multiple of the bet faced to the table's bet faced, clamped to the legal sizes; an
/// all-in stays an all-in.
pub fn translate(b: &Blueprint, node: usize, mv: Move, t: &Table) -> Move {
    match mv {
        Move::RaiseTo(x) => {
            let Some(l) = t.legal() else { return mv };
            let Some((lo, hi)) = l.raise else {
                return Move::Call;
            };
            if b.allin_to(x) {
                return Move::RaiseTo(hi);
            }
            let n = &b.tree.nodes[node];
            let bp_faced = (0..2)
                .map(|p| b.root.street_bet[p] as f64 + n.inv[p])
                .fold(0.0, f64::max);
            let ratio = x as f64 / bp_faced.max(1.0);
            let to = ((t.max_bet() as f64) * ratio).round() as i64;
            let to = to.clamp(lo, hi);
            if hi - to < ((hi - t.street_bet[l.seat]) as f64 * 0.15) as i64 {
                Move::RaiseTo(hi)
            } else {
                Move::RaiseTo(to)
            }
        }
        m => m,
    }
}
