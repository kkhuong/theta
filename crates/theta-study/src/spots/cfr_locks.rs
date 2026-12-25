//! Nodelocks in a `.cfr`: Pio's format holds the strategies and no nodelock, so Theta names the nodelocked hands in the settings beside it and puts the nodelocks
//! back when it opens the file. Until 2026-12-25 the settings had the decisions only (`locked`) and nothing put them back: the spot was listed as nodelocked and
//! played free, its exploitability read many times too high, and a solve that went on forgot them. A `.cfr` without Theta's settings has none, as in Pio.

use super::*;

/// In the settings: `{path: "all"}` or the hands of a nodelock on part of the range.
pub(super) const KEY: &str = "nodelocked_hands";

/// Every nodelock of Theta's (`postflop_lock`, a player model); Pio's own locks are not among them, nor what `postflop_lock` sets on a spot of Pio's algorithms
/// (Pio's locks too): empty then, so that the file does not pass for one from before. None without any.
pub(super) fn written(spot: &Spot) -> Result<Option<Value>, String> {
    let mut out = serde_json::Map::new();
    for path in spot.engine.locked_paths()? {
        let Some((_, mask)) = spot.engine.lock_at(&path)? else { continue };
        // (Hands without a row are blocked or not in the range: not free.)
        let (player, _) = spot.engine.with_game(|g| g.strategy_at(&path).map(|(p, _)| (p, ())))??;
        let dealt = spot.engine.dealt_hands(&path, player)?;
        let named: Vec<&String> = (0..NUM_COMBOS).filter(|&i| mask[i]).map(|i| &spot.hands[i]).collect();
        out.insert(path, if dealt.iter().all(|&i| mask[i]) { json!("all") } else { json!(named) });
    }
    Ok((!out.is_empty() || !spot.locked.is_empty()).then_some(Value::Object(out)))
}

/// Puts them back on an opened `.cfr`, their rows the file's strategies. A file from before names the decisions only: the whole decision then, and that is said.
pub(super) fn put_back(spot: &mut Spot, settings: &Value) -> Result<Option<String>, String> {
    let named = settings[KEY].as_object();
    let older: Vec<(String, Value)> = if named.is_none() { spot.locked.iter().map(|p| (p.clone(), json!("all"))).collect() } else { vec![] };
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
        spot.engine.fast_lock(&path, &rows, mask.as_deref())?;
    }
    if named.is_some() || !older.is_empty() {
        spot.results = spot_results(spot)?;
    }
    Ok((!older.is_empty()).then(|| {
        format!("this .cfr names the nodelocked decisions ({}) but not which hands: every hand of them is nodelocked now. If only some were, unlock and nodelock them again", older.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", "))
    }))
}
