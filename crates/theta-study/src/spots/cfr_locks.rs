//! Nodelocks in a `.cfr`: Pio's format holds the strategies and no nodelock, so Theta names the nodelocked hands in the settings beside it and puts the nodelocks
//! back when it opens the file. Until 2026-12-25 the settings had the decisions only (`locked`) and nothing put them back: the spot was listed as nodelocked and
//! played free, its exploitability read many times too high, and a solve that went on forgot them. A `.cfr` without Theta's settings has none, as in Pio.

use super::*;

/// In the settings: `{path: "all"}`, or the hands of a nodelock on part of the range.
///
/// The rule: a decision that was nodelocked is never opened free without a word.
pub(super) const KEY: &str = "nodelocked_hands";

/// Every decision nodelocked in any way: `postflop_lock`, a player model, Pio's commands (what `postflop_lock` uses on a spot of Pio's algorithms). None without any.
pub(super) fn written(spot: &Spot) -> Result<Option<Value>, String> {
    let mut out = serde_json::Map::new();
    let names = |mask: &dyn Fn(usize) -> bool| json!((0..NUM_COMBOS).filter(|&i| mask(i)).map(|i| &spot.hands[i]).collect::<Vec<_>>());
    for path in spot.engine.locked_paths()? {
        let hands = if let Some((_, mask)) = spot.engine.lock_at(&path)? {
            let player = spot.engine.with_game(|g| g.strategy_at(&path).map(|x| x.0))??;
            // (Hands blocked on the way have no row: not free ones.)
            let all = spot.engine.dealt_hands(&path, player)?.iter().all(|&i| mask[i]);
            if all { json!("all") } else { names(&|i| mask[i]) }
        } else {
            match spot.engine.pio_lock_at(&path)? {
                None => json!("all"),
                Some(held) => names(&|i| held.contains(&i)),
            }
        };
        out.insert(path, hands);
    }
    Ok((!out.is_empty()).then_some(Value::Object(out)))
}

/// Puts them back on an opened `.cfr`, their rows the file's strategies, all as Theta's nodelocks: the opened spot runs on Theta's kernel, whose measure knows no other. A file from before names the decisions only: the whole decision then, and that is said.
pub(super) fn put_back(spot: &mut Spot, settings: &Value) -> Result<Option<String>, String> {
    spot.file_notes.extend(settings[super::resolve::LEFT_OUT].as_array().into_iter().flatten().filter_map(Value::as_str).map(|w| format!("not in this .cfr: {w}")));
    let named = settings[KEY].as_object();
    let older: Vec<(String, Value)> = spot.kept.nodelocks.locked().iter().filter(|p| named.is_none_or(|n| !n.contains_key(*p))).map(|p| (p.clone(), json!("all"))).collect();
    for (path, hands) in named.into_iter().flatten().map(|(p, h)| (p.clone(), h.clone())).chain(older.iter().cloned()) {
        let mask = match hands.as_array() {
            None => None,
            Some(names) => {
                let mut m = vec![false; NUM_COMBOS];
                for n in names {
                    let i = spot.hands.iter().position(|h| Some(h.as_str()) == n.as_str()).ok_or_else(|| format!("{path}: {n} is not a hand"))?;
                    m[i] = true;
                }
                Some(m)
            }
        };
        let rows = spot.strategy(&path)?;
        super::lock::door::nodelock_unasked(spot, &path, &rows, mask.as_deref())?;
    }
    Ok((!older.is_empty()).then(|| {
        format!("this .cfr names the nodelocked decisions ({}) but not which hands: every hand of them is nodelocked now. If only some were, unlock and nodelock them again", older.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", "))
    }))
}
