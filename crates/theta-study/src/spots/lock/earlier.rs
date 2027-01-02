//! Earlier play held as it was solved, so that the ranges at a nodelocked decision arrive as before.

use super::*;

/// Earlier play kept as solved (`LockArgs::earlier`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Earlier {
    None,
    Line,
    Player,
    Streets,
}

impl Earlier {
    pub(super) fn of(a: &LockArgs) -> Result<Earlier, String> {
        let named = match a.earlier.as_deref() {
            None => None,
            Some("none") => Some(Earlier::None),
            Some("line") => Some(Earlier::Line),
            Some("player") => Some(Earlier::Player),
            Some("streets") => Some(Earlier::Streets),
            Some(x) => return Err(format!("earlier: \"{x}\" is not none, line, player or streets")),
        };
        match (named, a.freeze_line) {
            (Some(e), true) if e != Earlier::Line => Err("freeze_line is earlier: \"line\"; give one of them".into()),
            (Some(e), _) => Ok(e),
            (None, true) => Ok(Earlier::Line),
            (None, false) => Ok(Earlier::None),
        }
    }
}

/// `earlier`: nodelock the earlier play of `path` at its current strategy (decisions nodelocked already stay as they
/// are), recording each in `edit`. Returns the paths it nodelocked.
pub(super) fn hold_earlier(spot: &mut Spot, path: &str, earlier: Earlier, edit: &mut Edit) -> Result<Vec<String>, String> {
    let mut todo = Vec::new();
    match earlier {
        Earlier::None => {}
        Earlier::Line | Earlier::Player => {
            let who = match spot.node(path)? {
                NodeKind::Decision { player, .. } => player,
                _ => return Err(format!("{path} is not a decision")),
            };
            for prefix in decisions_before(spot, path)? {
                if let NodeKind::Decision { player, .. } = spot.node(&prefix)? {
                    if earlier == Earlier::Line || player == who {
                        todo.push(prefix);
                    }
                }
            }
        }
        Earlier::Streets => {
            // Pio's lock_up_to the street before this one: every decision of the tree dealt fewer cards.
            let street = match spot.node(path)? {
                NodeKind::Decision { board, .. } => board_cards(&board),
                _ => return Err(format!("{path} is not a decision")),
            };
            let mut stack = vec!["r:0".to_string()];
            while let Some(at) = stack.pop() {
                match spot.node(&at)? {
                    NodeKind::Decision { board, .. } if board_cards(&board) < street => todo.push(at.clone()),
                    NodeKind::Decision { .. } | NodeKind::End { .. } => continue,
                    // A deal to this street or later: nothing below it is earlier.
                    NodeKind::Chance { board } if board_cards(&board) + 1 >= street => continue,
                    NodeKind::Chance { .. } => {}
                }
                for c in spot.children(&at)?.into_iter().rev() {
                    stack.push(format!("{at}:{c}"));
                }
            }
        }
    }
    let mut out = Vec::new();
    for p in todo {
        if spot.kept.nodelocks.has(&p) {
            continue;
        }
        edit.remember(spot, &p)?;
        let model = model_beneath(spot, &p)?;
        let strat = spot.strategy(&p)?;
        if spot.fast {
            spot.engine.fast_lock(&p, &strat, None)?;
        } else {
            let numbers: Vec<String> = strat.iter().flat_map(|r| r.iter().map(|x| if x.is_finite() { format!("{x}") } else { "0".into() })).collect();
            spot.engine.cmd(&format!("set_strategy {p} {}", numbers.join(" ")))?;
            spot.engine.cmd(&format!("lock_node {p}"))?;
        }
        spot.kept.nodelocks.put(&p, Asked::EarlierPlay, model);
        out.push(p);
    }
    Ok(out)
}
