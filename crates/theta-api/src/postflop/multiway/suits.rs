//! What `postflop_solve_multiway` does and says about solving alike suits once: which tree is built, and the answer's `warnings` on it
//! (docs/reference/multiway.md, "Alike suits").

use super::Parsed;
use serde_json::{json, Value};
use theta_postflop::multiway::{solver::Game, twins};

/// What an answer says whose suit twins do not play alike (`Game::left_out_walks`).
const TWINS_APART: &str = "Matching hands (the same cards in other suits) were played differently in this solve, which should not happen. The EVs and \
    gains given are right: they were measured with every suit written out. Solve again with \"isomorphism\": false for an answer that treats the suits one by one.";

/// An entry of the answer's `warnings`.
fn said_of(code: &str, message: String) -> Value {
    json!({"code": code, "message": message})
}

/// Solves nobody has tested with cards left out of the tree (`multiway::twins::tested`) get the tree with every suit written out, and a warning that says so.
/// Where that does not fit in `max_memory` and the reduced one does, the reduced one stays, and the warning says that (whether it should is a question
/// for the owner: results/twin_check_multiway_2026-12-25). A save (`load`) opens as it was solved: one solved in full that does not fit is refused, with the memory it needs.
pub(super) fn written_out(parsed: &mut Parsed, ask: &twins::Ask, max_memory: usize, load: Option<&str>) -> Result<(), String> {
    use theta_postflop::multiway::solver::{estimate, range_swaps};
    let Err(what) = twins::tested(ask) else { return Ok(()) };
    let swaps = theta_postflop::tree::board_pairs(&parsed.cfg.board, &range_swaps(&parsed.cfg, &parsed.ranges));
    if parsed.cfg.board.len() == 5 || !swaps.contains(&true) {
        return Ok(());
    }
    let mut saved_in_full = false;
    if let Some(path) = load {
        let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?);
        saved_in_full = match theta_postflop::multiway::save::Index::read(&mut file)?.meta["isomorphic"].as_bool() {
            Some(true) => return Ok(()),
            said => said == Some(false),
        };
    }
    let mut full = parsed.cfg.clone();
    full.iso_swaps = [false; 6];
    let need = estimate(&full, &parsed.ranges, &parsed.payoff)?;
    // As `Game::new_with` chooses and refuses.
    let need = if ask.packed.unwrap_or(need.bytes > max_memory) { need.bytes_packed } else { need.bytes };
    let said = format!("Solving alike suits once has not been tested with {what}");
    let mb = |bytes: usize| bytes as f64 / 1048576.0;
    if need > max_memory && saved_in_full {
        return Err(format!("the saved solve has every suit written out and needs {:.0} MB of memory, more than the limit of {:.0} MB: raise memory_limit_mb", mb(need), mb(max_memory)));
    }
    if need > max_memory {
        parsed.warnings.push(said_of("suits_untested", format!(
            "{said}. The tree with every suit written out needs {:.0} MB of memory and the limit is {:.0} MB, so suits were solved once all the same. The EVs and gains given are checked for it.",
            mb(need),
            mb(max_memory)
        )));
    } else {
        parsed.warnings.push(said_of("suits_written_out", format!("{said}, so every suit was solved on its own: a larger tree and a slower solve.")));
        parsed.cfg = full;
    }
    Ok(())
}

/// `warnings` with a word on suit twins that were played differently in `g`, if they were.
pub(super) fn with_apart(mut warnings: Vec<Value>, g: &Game) -> Vec<Value> {
    if g.left_out_walks() > 0 {
        warnings.push(said_of("suits_apart", TWINS_APART.into()));
    }
    warnings
}

/// Those of `warnings` that say which tree was taken: an estimate alone gives them too, as it counts that tree.
pub(super) fn on_the_tree(warnings: &[Value]) -> Vec<&Value> {
    warnings.iter().filter(|w| w["code"].as_str().is_some_and(|c| c.starts_with("suits_"))).collect()
}
