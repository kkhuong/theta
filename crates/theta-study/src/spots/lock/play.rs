//! What each hand plays under a nodelock: from hands and ranges written down, or from shares of the range.

use super::*;

/// Whether the combo `hand` ("As4s") holds a card of `board` ("Ks9d5c", spaces or not; any case).
pub(super) fn blocked(hand: &str, board: &str) -> bool {
    let b = board.replace(' ', "").to_ascii_lowercase();
    let h = hand.to_ascii_lowercase();
    (0..b.len() / 2).any(|i| { let c = &b[2 * i..2 * i + 2]; c == &h[..2] || c == &h[2..] })
}

/// The new strategy rows of a lock and which hands it names.
pub(super) fn lock_rows(spot: &mut Spot, path: &str, args: &LockArgs, labels: &[String], blind: &mut usize, short: &mut Option<Fit>) -> Result<(Vec<Vec<f64>>, Vec<bool>), String> {
    let mut strategy = spot.strategy(path)?;
    let action_count = strategy.len();
    let mut named = vec![false; NUM_COMBOS];
    // The actions as postflop_node names them; the node's full report (hands' EVs) only for a frequency lock.
    let NodeKind::Decision { player, board, .. } = spot.node(path)? else {
        return Err(format!("{path} is not a decision"));
    };
    let actions = spot.actions(path)?;
    let ways = [args.strategy.is_some(), args.ranges.is_some(), args.frequency.is_some(), args.frequencies.is_some()].iter().filter(|x| **x).count();
    if ways > 1 {
        return Err("give one of strategy, ranges, frequency, frequencies".into());
    }
    if let Some(spec) = &args.strategy {
        if let Some(all) = spec.get("combos") {
            let numbers: Vec<f64> = serde_json::from_value(all.clone()).map_err(|_| "strategy combos: numbers".to_string())?;
            if numbers.len() != action_count * NUM_COMBOS {
                return Err(format!("strategy combos: {} numbers, not {} ({action_count} actions x 1326)", numbers.len(), action_count * NUM_COMBOS));
            }
            for place in 0..action_count {
                strategy[place].copy_from_slice(&numbers[place * NUM_COMBOS..(place + 1) * NUM_COMBOS]);
            }
            named = vec![true; NUM_COMBOS];
        }
        let mut set: Vec<Option<(u8, Vec<f64>)>> = vec![None; NUM_COMBOS];
        for (key, numbers) in spec.iter().filter(|(name, _)| name.as_str() != "combos") {
            let freqs: Vec<f64> = serde_json::from_value(numbers.clone()).map_err(|_| format!("strategy \"{key}\": an array of numbers"))?;
            if freqs.len() != action_count {
                return Err(format!("strategy \"{key}\": {} frequencies for {action_count} actions", freqs.len()));
            }
            let total: f64 = freqs.iter().sum();
            if !(total > 0.0) || freqs.iter().any(|f| *f < 0.0 || !f.is_finite()) {
                return Err(format!("strategy \"{key}\": frequencies must be at least 0 and not all 0"));
            }
            let freqs: Vec<f64> = freqs.iter().map(|f| f / total).collect();
            let (level, matches) = hands_named(spot, key);
            if matches.is_empty() {
                return Err(format!("strategy: \"{key}\" is not \"all\", a hand class or a hand"));
            }
            if level == 2 && blocked(&spot.hands[matches[0]], &board) {
                // With all_runouts, a combo the turn or river card blocks is not in the hand on that runout: nothing to
                // set there (it is set on every other). A card of the spot's own board is a mistake on any runout.
                if args.all_runouts && !blocked(&spot.hands[matches[0]], &spot.board) {
                    continue;
                }
                return Err(format!("strategy: {key} shares a card with the board {board}"));
            }
            for combo in matches {
                if set[combo].as_ref().is_none_or(|(l, _)| *l <= level) {
                    set[combo] = Some((level, freqs.clone()));
                }
            }
        }
        for (combo, s) in set.iter().enumerate() {
            if let Some((_, f)) = s {
                for place in 0..action_count {
                    strategy[place][combo] = f[place];
                }
                named[combo] = true;
            }
        }
    }
    if let Some(ranges) = &args.ranges {
        let mut range_weights = vec![vec![0.0f64; NUM_COMBOS]; action_count];
        for (key, text) in ranges {
            let place = action_index(&actions, key)?;
            let text = text.as_str().ok_or(format!("ranges \"{key}\": a range string"))?;
            let combos = crate::gtow::weights(&crate::gtow::Source { text: Some(text.to_string()), combos: None, file: None, line: None, actor: None })
                .map_err(|e| format!("ranges \"{key}\": {e}"))?;
            for combo in 0..NUM_COMBOS {
                range_weights[place][combo] += combos[combo];
            }
        }
        for combo in 0..NUM_COMBOS {
            let total: f64 = (0..action_count).map(|place| range_weights[place][combo]).sum();
            if total > 0.0 {
                for place in 0..action_count {
                    strategy[place][combo] = range_weights[place][combo] / total;
                }
                named[combo] = true;
            }
        }
    }
    let scaled = args.fit.as_deref() == Some("scale");
    if let (true, false) = (args.frequencies.is_some() || args.frequency.is_some(), scaled) {
        let asked = args.shares_asked(&actions)?;
        let hands = hands_to_set(spot, path, player, labels, &actions)?;
        if hands.iter().all(|hand| hand.weight <= 0.0) {
            return Err(super::exploit::no_hand_gets_to(path));
        }
        let fold = fold_of(&actions);
        let rare_bet = hands.iter().any(|hand| hand.call_over_fold.is_some());
        // (What is left of a hand that folds goes by what said that it does: the call, or the best there is.)
        let by_the_call = fold.is_some_and(|fold| folds_go_by_the_call(&asked, fold, rare_bet));
        for given in give_out(&hands, &asked, fold, rare_bet) {
            let hand = &hands[given.hand];
            let worth: Vec<Option<f64>> = (0..action_count).map(|place| hand.worth[place].filter(|_| !by_the_call || actions[place].action == Kind::Call)).collect();
            *blind += share_rest(&mut strategy, hand.at, &given.taken, &worth) as usize;
            named[hand.at] = true;
        }
        let set: Vec<usize> = (0..action_count).filter(|&place| asked[place].is_some()).collect();
        if let Some(fold) = fold.filter(|_| hands.iter().any(|hand| hand.never_folds)) {
            // (Where the fold is not set, a hand keeps its own of it in what is left.)
            keep_from_folding(spot, path, player, labels, &mut strategy, fold, &set)?;
            for &place in &set {
                *short = short.take().or(Fit::short_of(spot, &Share { path, player, actions: &actions, action: place, asked: asked[place].unwrap_or(0.0) }, &strategy)?);
            }
        }
    }
    if let Some(share_asked) = args.frequency.as_ref().filter(|_| scaled) {
        if !(0.0..=1.0).contains(&share_asked.frequency) {
            return Err(theta_runtime::fault::said::lock_frequency().text("frequency: between 0 and 1"));
        }
        let place = action_index(&actions, &share_asked.action)?;
        let fold = fold_of(&actions);
        let hands = hands_to_set(spot, path, player, labels, &actions)?;
        // Hands that never fold (`crate::unbeaten`): out of the count, with what the target leaves them. A fold 0 %; where
        // the action is the only other one, always.
        let mut never = vec![false; NUM_COMBOS];
        hands.iter().for_each(|hand| never[hand.at] = hand.never_folds);
        let forced = |combo: usize| match fold {
            Some(f) if never[combo] && f == place => Some(0.0),
            Some(_) if never[combo] && action_count == 2 => Some(1.0),
            _ => None,
        };
        let only = |place: usize, share: f64| (0..action_count).map(|other| (other == place).then_some(share)).collect::<Vec<_>>();
        let evs: std::collections::HashMap<usize, &[Option<f64>]> = hands.iter().map(|hand| (hand.at, hand.worth.as_slice())).collect();
        let range = spot.range_at(path, player)?;
        let weight = |combo: usize| range.get(combo).copied().unwrap_or(0.0).max(0.0);
        let all: f64 = (0..NUM_COMBOS).map(weight).sum();
        if all <= 0.0 {
            return Err(super::exploit::no_hand_gets_to(path));
        }
        let free: f64 = (0..NUM_COMBOS).filter(|&combo| forced(combo).is_none()).map(weight).sum();
        let given: f64 = (0..NUM_COMBOS).filter_map(|combo| forced(combo).map(|x| x * weight(combo))).sum();
        // What the other hands have to reach for the range to reach the number.
        let target = if free < all && free > 0.0 { ((share_asked.frequency * all - given) / free).clamp(0.0, 1.0) } else { share_asked.frequency };
        for combo in (0..NUM_COMBOS).filter(|&combo| weight(combo) > 0.0) {
            if let Some(x) = forced(combo) {
                share_rest(&mut strategy, combo, &only(place, x), evs.get(&combo).copied().unwrap_or(&[]));
                named[combo] = true;
            }
        }
        {
            // One factor for every hand: the action's share scaled toward the target from below,
            // the rest's share from above; the other actions keep their proportions.
            let now: f64 = (0..NUM_COMBOS).filter(|&combo| forced(combo).is_none()).map(|combo| weight(combo) * strategy[place][combo].max(0.0)).sum::<f64>() / free.max(1e-12);
            for combo in 0..NUM_COMBOS {
                if weight(combo) <= 0.0 || forced(combo).is_some() {
                    continue;
                }
                let old = strategy[place][combo].clamp(0.0, 1.0);
                let new = if target <= now { if now > 0.0 { old * target / now } else { 0.0 } } else { 1.0 - (1.0 - old) * (1.0 - target) / (1.0 - now).max(1e-12) };
                *blind += share_rest(&mut strategy, combo, &only(place, new), evs.get(&combo).copied().unwrap_or(&[])) as usize;
                named[combo] = true;
            }
        }
        if let (Some(fold), true) = (fold, free < all || never.iter().any(|x| *x)) {
            // (Another action's target leaves the rest as it was shared, a fold among it.)
            keep_from_folding(spot, path, player, labels, &mut strategy, fold, &[place])?;
            if free < all {
                *short = Fit::short_of(spot, &Share { path, player, actions: &actions, action: place, asked: share_asked.frequency }, &strategy)?.or(short.take());
            }
        }
    }
    Ok((strategy, named))
}

/// The hands of the decision `path` and what every action is worth to each, for a nodelock to shares of the range.
pub(in crate::spots) fn hands_to_set(spot: &mut Spot, path: &str, player: usize, labels: &[String], actions: &[Action]) -> Result<Vec<Hand>, Error> {
    let node = read_node(spot, path, labels.to_vec(), true)?;
    let values = action_values(spot, path, player, &node)?;
    let call = CallValue::at(spot, path, player, actions)?;
    let never = if fold_of(actions).is_some() { unbeaten_at(spot, path, player)? } else { vec![false; NUM_COMBOS] };
    let first_twins = spot.engine.first_suit_twins(path, player)?;
    let hand = |(at, weight, evs): (usize, f64, Vec<f64>)| Hand {
        at,
        first_twin: first_twins[at],
        weight,
        worth: evs.into_iter().map(|ev| ev.is_finite().then_some(ev)).collect(),
        call_over_fold: call.as_ref().and_then(|call| call.over_the_fold(at)),
        never_folds: never[at],
    };
    let mut hands: Vec<Hand> = values.into_iter().map(hand).collect();
    part_unlike_twins(&mut hands);
    Ok(hands)
}

/// Twins that are not worth the same are two hands: a nodelock that treats suits differently (AhKh bets) has set them apart since.
pub(super) fn part_unlike_twins(hands: &mut [Hand]) {
    let most = hands.iter().flat_map(|hand| hand.worth.iter().flatten()).fold(0.0, |most: f64, worth| most.max(worth.abs()));
    let alike = |x: Option<f64>, y: Option<f64>| x.zip(y).map_or(x.is_none() && y.is_none(), |(x, y)| (x - y).abs() <= TWINS_APART * most);
    let firsts: std::collections::HashMap<usize, (Vec<Option<f64>>, Option<f64>)> =
        hands.iter().filter(|hand| hand.first_twin == hand.at).map(|hand| (hand.at, (hand.worth.clone(), hand.call_over_fold))).collect();
    for hand in hands.iter_mut() {
        let same = firsts.get(&hand.first_twin).is_some_and(|(worth, call)| hand.worth.iter().zip(worth).all(|(x, y)| alike(*x, *y)) && alike(hand.call_over_fold, *call));
        if !same {
            hand.first_twin = hand.at;
        }
    }
}

/// Suit twins whose EVs differ by no more than this (of the largest EV at the decision) differ by rounding.
pub(super) const TWINS_APART: f64 = 1e-4;

/// Where the fold is among a decision's actions.
pub(in crate::spots) fn fold_of(actions: &[Action]) -> Option<usize> {
    actions.iter().position(|a| a.action == Kind::Fold)
}

/// The hands (1326) of who acts at `path` that never fold there: on the river, those nothing in the other's range beats
/// (`crate::unbeaten`, the one rule of every tool that moves hands to a number).
pub(in crate::spots) fn unbeaten_at(spot: &mut Spot, path: &str, player: usize) -> Result<Vec<bool>, String> {
    let NodeKind::Decision { board, .. } = spot.node(path)? else {
        return Err(format!("{path} is not a decision"));
    };
    let board = theta_postflop::cards::parse_board(&board.replace(' ', ""))?;
    if board.len() != 5 {
        return Ok(vec![false; NUM_COMBOS]);
    }
    let cards: Vec<(u8, u8)> = spot.hands.iter().map(|hand| theta_postflop::cards::parse_board(hand).map(|c| (c[0], c[1]))).collect::<Result<_, _>>()?;
    let theirs = spot.range_at(path, 1 - player)?;
    Ok(crate::unbeaten::unbeaten(&board, &cards, cards.iter().copied().zip(theirs)))
}

/// Takes the fold of the hands that never fold away and gives it to their other actions, as they share them (a hand that hardly took any:
/// the best by EV); the actions that are `set` keep their share while there is another. Gives the hands that never fold.
pub(in crate::spots) fn keep_from_folding(spot: &mut Spot, path: &str, player: usize, labels: &[String], strategy: &mut [Vec<f64>], fold: usize, set_actions: &[usize]) -> Result<Vec<bool>, String> {
    let never = unbeaten_at(spot, path, player)?;
    let folding_combos: Vec<usize> = never.iter().enumerate().filter(|(combo, never)| **never && strategy[fold][*combo] > 0.0).map(|x| x.0).collect();
    // The EVs, read once a hand asks for them: few do.
    let mut values: Option<std::collections::HashMap<usize, Vec<f64>>> = None;
    for combo in folding_combos {
        let extra = std::mem::replace(&mut strategy[fold][combo], 0.0);
        let mut takers: Vec<usize> = (0..strategy.len()).filter(|&action| action != fold && !set_actions.contains(&action)).collect();
        if takers.is_empty() {
            takers.extend(set_actions.iter().filter(|&&action| action != fold));
        }
        let had_played: f64 = takers.iter().map(|&action| strategy[action][combo].max(0.0)).sum();
        if had_played > HARDLY {
            takers.iter().for_each(|&action| strategy[action][combo] += extra * strategy[action][combo].max(0.0) / had_played);
        } else {
            if values.is_none() {
                let node = read_node(spot, path, labels.to_vec(), true)?;
                values = Some(action_values(spot, path, player, &node)?.into_iter().map(|(combo, _, ev)| (combo, ev)).collect());
            }
            let ev = |action: usize| values.as_ref().and_then(|values| values.get(&combo)).and_then(|v| v.get(action)).copied().filter(|x| x.is_finite()).unwrap_or(f64::NEG_INFINITY);
            let best = takers.iter().copied().reduce(|x, y| if ev(y) > ev(x) { y } else { x }).ok_or("a decision with a fold alone")?;
            strategy[best][combo] += extra;
        }
    }
    Ok(never)
}

/// Up to this much for all its other actions together a hand has not played them: an average over the iterations keeps what the first ones
/// tried and is never exactly 0, and in what proportions they tried it says nothing of the hand.
pub(super) const HARDLY: f64 = 1e-3;

/// Hand `i` takes each action that is `set` as often as it says, and the others the rest: as they shared it in the solve; a hand that hardly took any
/// of them ([`HARDLY`]), the best of them by EV. Where none has an EV either (nobody ever got there), as they shared it all the same, or
/// equal shares: true then, for the answer to say.
pub(super) fn share_rest(strat: &mut [Vec<f64>], i: usize, set: &[Option<f64>], evs: &[Option<f64>]) -> bool {
    let rest = (1.0 - set.iter().flatten().sum::<f64>()).max(0.0);
    let open: Vec<usize> = (0..strat.len()).filter(|&j| set[j].is_none()).collect();
    let others: f64 = open.iter().map(|&j| strat[j][i].max(0.0)).sum();
    let ev = |j: usize| evs.get(j).copied().flatten().filter(|x| x.is_finite());
    let best = open.iter().copied().filter(|&j| ev(j).is_some()).max_by(|&x, &y| ev(x).partial_cmp(&ev(y)).unwrap_or(std::cmp::Ordering::Equal).then(y.cmp(&x)));
    for (j, share) in set.iter().enumerate() {
        strat[j][i] = if let Some(share) = share {
            *share
        } else if let (true, Some(best)) = (others <= HARDLY, best) {
            if j == best { rest } else { 0.0 }
        } else if others > 0.0 {
            rest * strat[j][i].max(0.0) / others
        } else {
            rest / open.len() as f64
        };
    }
    others <= 0.0 && best.is_none() && open.len() > 1 && rest > 0.0
}
