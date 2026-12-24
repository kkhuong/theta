//! Betting trees of one street for the matrix solver (`theta_preflop::play_matrix`), built with the rules
//! engine itself (`rules.rs`), so every action in a tree is legal at the table: bet menus,
//! extra exact actions on the line actually played, and the leaf discount model.

use crate::rules::{Kind, Move, Table};
use theta_preflop::play_matrix::{MNode, Term};

/// A street's tree: the solver's nodes and, per decision, the moves of its children.
pub struct StreetTree {
    pub nodes: Vec<MNode>,
    pub moves: Vec<Vec<Move>>,
}

/// One action on a street as it identifies a line: seat, what and the street total after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Step {
    pub seat: usize,
    pub mv: Move,
}

/// The line of the current street so far, as moves.
pub fn line_of(t: &Table) -> Vec<Step> {
    line_of_street(t, t.street)
}

/// The line of one street, as moves.
pub fn line_of_street(t: &Table, street: usize) -> Vec<Step> {
    t.actions_on(street)
        .into_iter()
        .map(|a| Step {
            seat: a.seat,
            mv: match a.kind {
                Kind::Fold => Move::Fold,
                Kind::Check => Move::Check,
                Kind::Call => Move::Call,
                _ => Move::RaiseTo(a.to),
            },
        })
        .collect()
}

/// Bet menu of one street, in fractions: bets as a share of the pot, raises as a share of the pot
/// after calling (added to the bet faced), with a cap on bets and raises; all-in is always offered
/// where a raise is allowed. Preflop uses raise-to multiples instead (`preflop_menu`).
#[derive(Clone, Debug)]
pub struct Menu {
    pub bets: Vec<f64>,
    pub raises: Vec<f64>,
    pub cap: usize,
}

pub fn raises_on_street(t: &Table) -> usize {
    t.actions_on(t.street)
        .iter()
        .filter(|a| matches!(a.kind, Kind::Bet | Kind::Raise))
        .count()
}

/// Turn wanted raise-to totals into legal, distinct moves (a size within 15% of the stack
/// behind becomes the all-in), plus fold / check / call.
pub fn legal_moves(t: &Table, wanted: &[i64], allin: bool) -> Vec<Move> {
    let Some(l) = t.legal() else { return vec![] };
    let mut out = vec![];
    if l.fold {
        out.push(Move::Fold);
    }
    if l.check {
        out.push(Move::Check);
    }
    if l.call.is_some() {
        out.push(Move::Call);
    }
    if let Some((lo, hi)) = l.raise {
        let mut sizes: Vec<i64> = vec![];
        for &w in wanted {
            let mut to = w.clamp(lo, hi);
            if hi - to < ((hi - t.street_bet[l.seat]) as f64 * 0.15) as i64 {
                to = hi;
            }
            sizes.push(to);
        }
        if allin {
            sizes.push(hi);
        }
        sizes.sort_unstable();
        sizes.dedup();
        out.extend(sizes.into_iter().map(Move::RaiseTo));
    }
    out
}

pub fn postflop_menu(t: &Table, m: &Menu) -> Vec<Move> {
    let Some(l) = t.legal() else { return vec![] };
    let pot = t.pot() as f64;
    let facing = (t.max_bet() - t.street_bet[l.seat]) as f64;
    let n = raises_on_street(t);
    let wanted: Vec<i64> = if n >= m.cap {
        vec![]
    } else if t.max_bet() == 0 {
        m.bets.iter().map(|f| (f * pot).round() as i64).collect()
    } else {
        m.raises
            .iter()
            .map(|f| t.max_bet() + (f * (pot + facing)).round() as i64)
            .collect()
    };
    legal_moves(t, &wanted, n < m.cap + 1)
}

/// Preflop sizes: the first raise to 2.5bb (2bb at 25bb or less), a raise of a limp to 3.5bb,
/// a 3-bet to 3x, a 4-bet to 2.3x the bet faced, then all-in only; all-in always offered.
pub fn preflop_menu(t: &Table) -> Vec<Move> {
    let bb = t.structure.big_blind;
    let n = raises_on_street(t);
    let max = t.max_bet();
    let deep = t.structure.stack > 25 * bb;
    let wanted: Vec<i64> = match n {
        0 if max <= bb && t.street_bet[t.to_act.unwrap_or(0)] < bb => {
            vec![if deep { bb * 5 / 2 } else { bb * 2 }]
        }
        0 => vec![bb * 7 / 2],
        1 => vec![max * 3],
        2 => vec![(max as f64 * 2.3).round() as i64],
        _ => vec![],
    };
    legal_moves(t, &wanted, true)
}

/// Builds a street's tree from `root` (a table whose street is the one to solve). `menu` gives
/// each decision's moves; `extra` are moves to add on the line actually played: `(steps, mv)`
/// adds `mv` at the node reached by `steps`. `discount` values a leaf (the street ended with
/// chips behind).
pub fn build(
    root: &Table,
    menu: &dyn Fn(&Table) -> Vec<Move>,
    extra: &[(Vec<Step>, Move)],
    discount: &dyn Fn(&Table) -> f32,
) -> StreetTree {
    let mut tree = StreetTree {
        nodes: vec![],
        moves: vec![],
    };
    let base = root.committed;
    let street = root.street;
    let start_len = line_of(root).len();
    rec(
        root, &mut tree, menu, extra, discount, base, street, start_len,
    );
    tree
}

#[allow(clippy::too_many_arguments)]
fn rec(
    t: &Table,
    tree: &mut StreetTree,
    menu: &dyn Fn(&Table) -> Vec<Move>,
    extra: &[(Vec<Step>, Move)],
    discount: &dyn Fn(&Table) -> f32,
    base: [i64; 2],
    street: usize,
    start_len: usize,
) -> usize {
    let id = tree.nodes.len();
    let inv = [
        (t.committed[0] - base[0]) as f64,
        (t.committed[1] - base[1]) as f64,
    ];
    let pot = t.pot() as f64;
    tree.nodes.push(MNode {
        player: None,
        children: vec![],
        term: None,
        pot,
        inv,
        locked: None,
    });
    tree.moves.push(vec![]);
    if t.finished {
        tree.nodes[id].term = Some(match t.folded {
            Some(f) => Term::Fold { folder: f },
            None => Term::Showdown {
                allin: true,
                discount: 0.0,
            },
        });
        return id;
    }
    if t.street != street {
        tree.nodes[id].term = Some(Term::Showdown {
            allin: false,
            discount: discount(t),
        });
        return id;
    }
    let mut moves = menu(t);
    let line = line_of(t);
    let here = &line[start_len.min(line.len())..];
    for (steps, mv) in extra {
        if steps.as_slice() == here && !moves.contains(mv) && t.clone().apply(*mv).is_ok() {
            moves.push(*mv);
        }
    }
    let seat = t.to_act.unwrap();
    let mut children = vec![];
    for &m in &moves {
        let mut next = t.clone();
        next.apply(m).expect("menu moves are legal");
        children.push(rec(
            &next, tree, menu, extra, discount, base, street, start_len,
        ));
    }
    tree.nodes[id].player = Some(seat);
    tree.nodes[id].children = children;
    tree.moves[id] = moves;
    id
}

/// Child positions of the line `steps` from the root of `tree` (None when it leaves the tree).
pub fn path_of(tree: &StreetTree, steps: &[Step]) -> Option<Vec<usize>> {
    let mut i = 0;
    let mut path = vec![];
    for s in steps {
        let a = tree.moves[i].iter().position(|m| *m == s.mv)?;
        path.push(a);
        i = tree.nodes[i].children[a];
    }
    Some(path)
}

/// The leaf discount: the out-of-position player's lost share of its equity at a leaf with
/// `streets_left` streets of betting to come, growing with the stack-to-pot ratio up to `max`.
pub fn leaf_discount(t: &Table, max: f64) -> f32 {
    let behind = t.stacks[0].min(t.stacks[1]) as f64;
    let spr = behind / t.pot().max(1) as f64;
    (max * (spr / 6.0).min(1.0)) as f32
}
