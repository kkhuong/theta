//! What of a file's list (`settings.inputs`) is in its fingerprint beside the game as it was built: everything but [`LEFT_OUT`], so that two files with one
//! fingerprint have one answer, and a field added later is in it unless somebody decides otherwise here.
//!
//! The fingerprint of a file is SHA-256 over the 64 hex digits of the game's own (`theta-postflop/src/save.rs`, `multiway/save.rs`, `theta-save/src/fingerprint.rs`),
//! then [`of_a_list`]. The list's own numbers, not what the ends are computed to pay: that differs in the last bit between machines.

use serde_json::Value;

/// Fields of a list that are not in it, by their place, and why.
pub const LEFT_OUT: [(&str, &str); 11] = [
    ("version", "the form of the list, not the game"),
    ("poker_game", "the first word of the game's own fingerprint"),
    ("betting", "the second word of it"),
    ("algorithm", "how the hand is solved, not which hand"),
    ("hands", "the game as built has every hand with its weight; one a board card blocks is no hand"),
    ("rake", "the game as built has it"),
    ("table", "the hand as built has all of it"),
    ("blinds_given", "words: whether the call named the blinds"),
    ("flop_values/accuracy_of", "what the flop solves' accuracy is held against: how exact they are, no part of the game (`gains::Rule`)"),
    ("payoffs/method_chosen", "words: who chose the method; the method is in it"),
    ("payoffs/model/method_chosen", "the same"),
];

/// Fields that change an answer only where the next hands are played (FGS, the continuation model).
const OF_THE_NEXT_HANDS: [&str; 4] = ["small_blind", "big_blind", "ante", "ante_type"];

/// The list's part of the fingerprint. An object: `{`, then its fields by name in the order of their bytes, each the name, a 0 and the value, then `}`; a
/// field that is null is as one that is not there. A list: `[`, its values, `]`. A number: `n` and its 64 bits (f64, little-endian). A text: `s`, its
/// bytes and a 0. `t` true, `f` false, `z` null in a list.
pub fn of_a_list(list: &Value) -> Vec<u8> {
    let mut v = list.clone();
    let Some(m) = v.as_object_mut() else { return vec![] };
    let drop_at = |m: &mut serde_json::Map<String, Value>, place: &str| {
        let (parent, name) = place.rsplit_once('/').map_or((None, place), |(p, n)| (Some(p), n));
        let within = match parent {
            None => Some(m),
            Some(p) => p.split('/').try_fold(m, |m, k| m.get_mut(k)?.as_object_mut()),
        };
        within.map(|m| m.remove(name));
    };
    LEFT_OUT.iter().for_each(|(place, _)| drop_at(m, place));
    let payoffs = &list["payoffs"];
    let model = if payoffs["model"].is_object() { &payoffs["model"] } else { payoffs };
    if payoffs.is_null() {
        // (HRC's rules are about what the ends pay and the hand before the flop, whose own fingerprint has them.)
        drop_at(m, "rules");
    }
    if !["fgs", "continuation"].iter().any(|n| model["name"] == *n) {
        OF_THE_NEXT_HANDS.iter().chain(&["payoffs/moving_button"]).for_each(|place| drop_at(m, place));
    } else if [&list["ante"], &model["next_level"]["ante"]].iter().all(|a| a.as_f64().is_none_or(|a| a == 0.0)) {
        // (Nothing is posted, whoever would.)
        drop_at(m, "ante_type");
    }
    let mut out = vec![];
    put(&v, &mut out);
    out
}

/// Any words in the bytes [`of_a_list`] writes, for a checksum: no order of names, no way of writing a number is in them.
pub fn in_bytes(v: &Value) -> Vec<u8> {
    let mut out = vec![];
    put(v, &mut out);
    out
}

fn put(v: &Value, out: &mut Vec<u8>) {
    let text = |s: &str, out: &mut Vec<u8>| {
        out.extend(s.as_bytes());
        out.push(0);
    };
    match v {
        Value::Null => out.push(b'z'),
        Value::Bool(b) => out.push(if *b { b't' } else { b'f' }),
        Value::Number(n) => {
            out.push(b'n');
            // (-0 is 0.)
            out.extend((n.as_f64().unwrap_or(f64::NAN) + 0.0).to_le_bytes());
        }
        Value::String(s) => {
            out.push(b's');
            text(s, out);
        }
        Value::Array(l) => {
            out.push(b'[');
            l.iter().for_each(|x| put(x, out));
            out.push(b']');
        }
        Value::Object(m) => {
            out.push(b'{');
            let mut fields: Vec<_> = m.iter().filter(|(_, x)| !x.is_null()).collect();
            fields.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
            for (k, x) in fields {
                text(k, out);
                put(x, out);
            }
            out.push(b'}');
        }
    }
}

/// What is said of a file whose fingerprint is another than the game's that was built from it. `what`: "game" or "hand".
pub fn another(what: &str, here: &str, there: &Value) -> String {
    let there: String = there.as_str().unwrap_or("none").chars().take(64).collect();
    format!("this Theta builds another {what} from the file's settings than the one it was solved on (its fingerprint is {here}, the file says {there})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_list_in_bytes() {
        let n = |x: f64| [&b"n"[..], &x.to_le_bytes()].concat();
        let list = json!({"version": 1, "rules": "hrc", "small_blind": 1, "ante": 0, "ante_type": "every_player", "tree": {"pot": 3}, "of_later": null, "start": {"board": "x", "line": "y"}, "bunching": {"b": [true, null, 2], "a": "x"}, "payoffs": null});
        assert_eq!(of_a_list(&list), [&b"{bunching\0{a\0sx\0b\0[tz"[..], &n(2.0), b"]}start\0{board\0sx\0line\0sy\0}tree\0{pot\0", &n(3.0), b"}}"].concat());
        // Icm: the rules count, blinds and the button do not; with the next hands they do.
        let icm = json!({"rules": "hrc", "small_blind": 1, "ante": 0, "ante_type": "every_player", "payoffs": {"moving_button": true, "model": {"name": "icm", "method_chosen": "auto"}}});
        assert_eq!(of_a_list(&icm), b"{payoffs\0{model\0{name\0sicm\0}}rules\0shrc\0}");
        assert_eq!(of_a_list(&json!({"bunching": -0.0})), of_a_list(&json!({"bunching": 0})));
        // How exact the flop solves behind a hand are is no part of it.
        let flops = |more: Value| of_a_list(&json!({"flop_values": more}));
        let (mean, largest) = (json!({"flops": 8, "accuracy_of": "mean gain"}), json!({"flops": 8, "accuracy_of": "largest gain"}));
        assert!(flops(mean) == flops(json!({"flops": 8})) && flops(largest) == flops(json!({"flops": 8})) && flops(json!({"flops": 9})) != flops(json!({"flops": 8})));
        let mut fgs = icm.clone();
        fgs["payoffs"]["model"]["name"] = json!("fgs");
        assert_eq!(of_a_list(&fgs), [&b"{ante\0"[..], &n(0.0), b"payoffs\0{model\0{name\0sfgs\0}moving_button\0t}rules\0shrc\0small_blind\0", &n(1.0), b"}"].concat());
        fgs["payoffs"]["model"]["next_level"] = json!({"ante": 2});
        assert!(of_a_list(&fgs).windows(9).any(|w| w == b"ante_type"));
    }
}
